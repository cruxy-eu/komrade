//! The sessions on a control server of their own, spoken to through their client, as the desktop app does.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use komrade_control_api::{Revision, RunId};
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError, StreamError};
use komrade_control_server::{
    AttachError, ControlPlane, ControlServer, ControlServerConfiguration, Output,
};
use komrade_kernel::{AskedBy, WorkspaceAddress};
use komrade_sessions_client::{
    Agent, AgentCli, AgentEvent, AgentState, AgentToStart, Caller, ClientName, EndSession,
    EndSessionError, Lasts, Lobby, OpenTerminal, OpenTerminalError, Opened, Place, PruneSessions,
    PruneSessionsError, Pruned, ReadTerminal, ReadTerminalError, Received, RenameSession,
    RenameSessionError, ReportAgent, ReportAgentError, Reported, Running, Screen, Session,
    SessionId, SessionList, SessionListChange, SessionName, SessionRole, SessionsClient,
    SetMainSession, SetMainSessionError, Sizing, Speaker, StartSession, StartSessionError,
    StartSessionWithAgent, StartShell, StartShellError, StartTerminal, StartTerminalError,
    StartedBy, StartedShell, StartedTerminal, StreamMessage, SubjectStreamError, Terminal,
    TerminalEnd, TerminalName, TerminalOf, TerminalOutcome, TerminalSize, TerminalState,
    TerminalView, Timestamp, WhatRuns, WhatRunsError, Window,
};
use komrade_sessions_server::{
    AttachedTerminal, EndAllError, KeepPlacesError, ListSessionsError, SessionAddresses,
    SessionOfWorkspace, SessionsContext, SessionsHandle, SessionsSeen, SessionsServer,
    TerminalsSeen, Ticks, WhileWorking,
};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::sync::{Notify, mpsc, watch};

const SESSION: &str = "a1b2c3d4";
const OTHER: &str = "e5f6a7b8";

fn session(id: &str, name: &str) -> Session {
    Session {
        id: SessionId::from(id),
        place: Place::Free,
        name: name.to_owned(),
        terminal: name.to_owned(),
        state: TerminalState::Live,
        directory: "/work".into(),
        branch: None,
        prompt: None,
        started_at: Timestamp::UNIX_EPOCH,
        agent: None,
        conversation: None,
        role: komrade_sessions_client::SessionRole::Other,
    }
}

/// Opening the session `id` in the client that I used last.
fn session_of(id: SessionId) -> OpenTerminal {
    OpenTerminal {
        of: TerminalOf::Session { id },
        client: None,
    }
}

/// Sessions in a list, which a test changes behind the back of the server, as a hand on tmux does.
#[derive(Clone, Default)]
struct Told {
    list: Arc<Mutex<SessionList>>,
    fails: Arc<Mutex<Fails>>,
    looks: Arc<watch::Sender<usize>>,
    looking: Arc<AtomicBool>,
    overlapped: Arc<AtomicBool>,
    /// What it was told of the workspaces, in order.
    of_workspaces: Arc<Mutex<Vec<String>>>,
    /// Why no session of a workspace ends, when none does.
    stays: Arc<Mutex<Option<String>>>,
    /// How many more times the places cannot be kept.
    fails_to_keep: Arc<Mutex<u32>>,
    /// Whoever ended a session from inside a terminal, last.
    caller: Arc<Mutex<Option<Caller>>>,
    /// Who asked for the starts and the ends, in order.
    asked_by: Arc<Mutex<Vec<AskedBy>>>,
    /// Whoever holds it holds up whatever it is told of the workspaces.
    hanging: Arc<tokio::sync::Mutex<()>>,
    /// The terminals that followers are attached to.
    attaches: Arc<Attaches>,
}

/// What happened to the terminals that followers were attached to.
#[derive(Default)]
struct Attaches {
    /// What they were told, in order.
    told: Mutex<Vec<String>>,
    /// Draws on the terminal that was attached last.
    draws: Mutex<Option<mpsc::UnboundedSender<Output<TerminalEnd>>>>,
    /// How many are attached.
    open: watch::Sender<usize>,
}

impl Attaches {
    fn draw(&self, output: Output<TerminalEnd>) {
        let draws = self.draws.lock().unwrap();
        draws.as_ref().unwrap().send(output).unwrap();
    }

    fn told(&self) -> Vec<String> {
        self.told.lock().unwrap().clone()
    }

    /// Waits until the terminals were told `count` things.
    async fn told_all(&self, count: usize) {
        let told = async {
            while self.told().len() < count {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        soon(told).await;
    }

    /// Waits until nobody is attached any more.
    async fn all_let_go(&self) {
        let mut open = self.open.subscribe();
        soon(open.wait_for(|open| *open == 0)).await.unwrap();
    }
}

/// A terminal that draws what the test says, and takes everything but `hang`, which it waits with for ever.
struct TestTerminal {
    draws: tokio::sync::Mutex<mpsc::UnboundedReceiver<Output<TerminalEnd>>>,
    attaches: Arc<Attaches>,
}

impl TestTerminal {
    fn tell(&self, told: String) {
        self.attaches.told.lock().unwrap().push(told);
    }
}

impl Drop for TestTerminal {
    fn drop(&mut self) {
        self.attaches.open.send_modify(|open| *open -= 1);
    }
}

impl AttachedTerminal for TestTerminal {
    async fn next(&self) -> Output<TerminalEnd> {
        match self.draws.lock().await.recv().await {
            Some(output) => output,
            None => std::future::pending().await,
        }
    }

    async fn type_bytes(&self, bytes: Vec<u8>) {
        let typed = String::from_utf8(bytes).unwrap();
        self.tell(format!("type {typed}"));
        if typed == "hang" {
            std::future::pending::<()>().await;
        }
    }

    async fn resize(&self, size: TerminalSize) {
        self.tell(format!("resize {}x{}", size.columns(), size.rows()));
    }

    async fn set_sizing(&self, sizing: Sizing) {
        self.tell(format!("{sizing:?}"));
    }
}

/// What `work` comes to, which must not take long.
async fn soon<T>(work: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), work)
        .await
        .expect("it takes too long")
}

/// What of a look fails.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Fails {
    #[default]
    Nothing,
    Records,
    Tmux,
    /// The look panics.
    Everything,
}

impl Told {
    fn change(&self, change: SessionListChange) {
        self.list.lock().unwrap().apply(change);
    }

    fn fail(&self, fails: Fails) {
        *self.fails.lock().unwrap() = fails;
    }

    /// Waits until the sessions were looked at `looks` times in all.
    async fn looked(&self, looks: usize) {
        let mut seen = self.looks.subscribe();
        seen.wait_for(|seen| *seen >= looks).await.unwrap();
    }

    fn find(&self, id: &SessionId) -> Option<Session> {
        let list = self.list.lock().unwrap();
        list.sessions
            .iter()
            .find(|session| session.id == *id)
            .cloned()
    }
}

impl SessionsContext for Told {
    type Attached = TestTerminal;

    async fn attach(
        &self,
        id: SessionId,
        view: TerminalView,
    ) -> Result<TestTerminal, AttachError<TerminalEnd>> {
        let session = self.find(&id).ok_or(AttachError::UnknownSubject)?;
        let ended = |end| Err(AttachError::Ended { end });
        match session.state {
            TerminalState::Live => {}
            TerminalState::Unknown => {
                return ended(TerminalEnd::NotShown {
                    reason: "tmux hangs".to_owned(),
                    lasts: Lasts::ForNow,
                });
            }
            _ => return ended(TerminalEnd::SessionEnded),
        }
        let (draws, drawn) = mpsc::unbounded_channel();
        *self.attaches.draws.lock().unwrap() = Some(draws);
        self.attaches.open.send_modify(|open| *open += 1);
        let terminal = TestTerminal {
            draws: tokio::sync::Mutex::new(drawn),
            attaches: Arc::clone(&self.attaches),
        };
        let (columns, rows) = (view.size.columns(), view.size.rows());
        terminal.tell(format!("attach {columns}x{rows} {:?}", view.sizing));
        Ok(terminal)
    }

    async fn addresses(&self) -> Result<SessionAddresses, ListSessionsError> {
        Ok(SessionAddresses::default())
    }

    async fn list(&self) -> Result<SessionsSeen, ListSessionsError> {
        if self.looking.swap(true, Ordering::SeqCst) {
            self.overlapped.store(true, Ordering::SeqCst);
        }
        tokio::task::yield_now().await;
        let SessionList {
            mut sessions,
            terminals,
        } = self.list.lock().unwrap().clone();
        let fails = *self.fails.lock().unwrap();
        self.looking.store(false, Ordering::SeqCst);
        self.looks.send_modify(|looks| *looks += 1);
        match fails {
            Fails::Nothing => Ok(SessionsSeen {
                sessions,
                terminals: TerminalsSeen::Listed(terminals),
            }),
            Fails::Everything => panic!("a look panics in this test"),
            Fails::Records => Err(ListSessionsError {
                reason: "the records are locked".to_owned(),
            }),
            Fails::Tmux => {
                for session in &mut sessions {
                    session.state = TerminalState::Unknown;
                }
                Ok(SessionsSeen {
                    sessions,
                    terminals: TerminalsSeen::NotListed,
                })
            }
        }
    }

    async fn start(
        &self,
        asked_by: AskedBy,
        start: StartSession,
    ) -> Result<Session, StartSessionError> {
        let name = start.name.ok_or_else(|| StartSessionError::NotStarted {
            reason: "no name".to_owned(),
        })?;
        let session = session(OTHER, name.as_str());
        self.asked_by.lock().unwrap().push(asked_by);
        self.change(SessionListChange::SessionChanged {
            session: Box::new(session.clone()),
        });
        Ok(session)
    }

    async fn rename(&self, rename: RenameSession) -> Result<Session, RenameSessionError> {
        let held = self
            .find(&rename.id)
            .ok_or(RenameSessionError::UnknownSession)?;
        let session = Session {
            name: rename.name.as_str().to_owned(),
            ..held
        };
        self.change(SessionListChange::SessionChanged {
            session: Box::new(session.clone()),
        });
        Ok(session)
    }

    async fn set_main(&self, id: SessionId) -> Result<Session, SetMainSessionError> {
        let held = self.find(&id).ok_or(SetMainSessionError::UnknownSession)?;
        let session = Session {
            role: SessionRole::Main,
            ..held
        };
        self.change(SessionListChange::SessionChanged {
            session: Box::new(session.clone()),
        });
        Ok(session)
    }

    async fn end(&self, asked_by: AskedBy, end: EndSession) -> Result<Session, EndSessionError> {
        let EndSession { id, caller, .. } = end;
        *self.caller.lock().unwrap() = caller;
        self.asked_by.lock().unwrap().push(asked_by);
        let held = self.find(&id).ok_or(EndSessionError::UnknownSession)?;
        self.change(SessionListChange::SessionRemoved { id });
        Ok(held)
    }

    async fn prune(&self, _: AskedBy, ids: Vec<SessionId>) -> Result<Pruned, PruneSessionsError> {
        let mut list = self.list.lock().unwrap();
        let (sessions, left) = list
            .sessions
            .drain(..)
            .partition(|session| session.state == TerminalState::Gone && ids.contains(&session.id));
        list.sessions = left;
        Ok(Pruned { sessions })
    }

    async fn start_terminal(&self, id: SessionId) -> Result<StartedTerminal, StartTerminalError> {
        let held = self.find(&id).ok_or(StartTerminalError::UnknownSession)?;
        let session = Session {
            state: TerminalState::Live,
            ..held
        };
        self.change(SessionListChange::SessionChanged {
            session: Box::new(session.clone()),
        });
        Ok(StartedTerminal {
            outcome: TerminalOutcome::Started,
            session,
        })
    }

    async fn report_agent(&self, report: ReportAgent) -> Result<Reported, ReportAgentError> {
        let AgentEvent::Became { status, .. } = report.event else {
            return Ok(Reported::Unchanged);
        };
        let held = self.find(&report.session).unwrap();
        if held.agent.is_some_and(|agent| agent.status == status) {
            return Ok(Reported::Unchanged);
        }
        let agent = Some(Agent {
            cli: report.cli,
            status,
            since: report.at,
        });
        self.change(SessionListChange::SessionChanged {
            session: Box::new(Session { agent, ..held }),
        });
        Ok(Reported::Changed)
    }

    async fn start_shell(&self, directory: PathBuf) -> Result<StartedShell, StartShellError> {
        Ok(StartedShell {
            outcome: TerminalOutcome::Started,
            terminal: directory.display().to_string(),
        })
    }

    async fn open(&self, open: OpenTerminal) -> Result<Opened, OpenTerminalError> {
        match (open.of, open.client) {
            (TerminalOf::Session { id }, None) => self
                .find(&id)
                .map(|_| Opened::Shown)
                .ok_or(OpenTerminalError::UnknownSession),
            (TerminalOf::Terminal { name }, Some(client)) if name.as_str() == "notes" => {
                assert_eq!(client.as_str(), "/dev/ttys004");
                Ok(Opened::Shown)
            }
            _ => Err(OpenTerminalError::UnknownTerminal),
        }
    }

    async fn read_terminal(&self, terminal: TerminalName) -> Result<Screen, ReadTerminalError> {
        if terminal.as_str() == "notes" {
            Ok(Screen {
                text: "$ ls\n".to_owned(),
            })
        } else {
            Err(ReadTerminalError::UnknownTerminal)
        }
    }

    async fn what_runs(&self, id: SessionId) -> Result<Running, WhatRunsError> {
        match id.as_str() {
            SESSION => Ok(Running::AProgram),
            _ => Err(WhatRunsError::UnknownSession),
        }
    }

    async fn state_places(&self, places: BTreeMap<PathBuf, Place>) -> Result<(), KeepPlacesError> {
        // Whoever is told next waits for this one.
        tokio::task::yield_now().await;
        let _hanging = self.hanging.lock().await;
        let told = format!("{} places", places.len());
        self.of_workspaces.lock().unwrap().push(told);
        Ok(())
    }

    async fn enroll(
        &self,
        workspace: WorkspaceAddress,
        directory: &Path,
    ) -> Result<(), KeepPlacesError> {
        let told = format!("enroll {workspace} at {}", directory.display());
        self.of_workspaces.lock().unwrap().push(told);
        Err(KeepPlacesError {
            reason: "the disk is full".to_owned(),
        })
    }

    async fn keep_places(&self) -> Result<(), KeepPlacesError> {
        self.of_workspaces.lock().unwrap().push("keep".to_owned());
        let mut fails = self.fails_to_keep.lock().unwrap();
        if *fails == 0 {
            return Ok(());
        }
        *fails -= 1;
        Err(KeepPlacesError {
            reason: "the disk is full".to_owned(),
        })
    }

    async fn sessions_of(
        &self,
        _: &WorkspaceAddress,
        _: BTreeMap<PathBuf, Place>,
    ) -> Result<Vec<SessionOfWorkspace>, ListSessionsError> {
        Ok(Vec::new())
    }

    async fn end_all_of(
        &self,
        asked_by: AskedBy,
        workspace: WorkspaceAddress,
        places: BTreeMap<PathBuf, Place>,
        going: Vec<PathBuf>,
        while_working: WhileWorking,
        caller: Option<Caller>,
    ) -> Result<(), EndAllError> {
        *self.caller.lock().unwrap() = caller;
        self.asked_by.lock().unwrap().push(asked_by);
        let _hanging = self.hanging.lock().await;
        let mut told = format!("end {workspace}, {} places, {going:?}", places.len());
        match while_working {
            WhileWorking::Each => told.push_str(", each while it works"),
            WhileWorking::NoneAtAll => told.push_str(", none at all"),
            WhileWorking::Named(named) => {
                for id in named {
                    told.push_str(&format!(", {id} while it works"));
                }
            }
        }
        self.of_workspaces.lock().unwrap().push(told);
        match self.stays.lock().unwrap().clone() {
            Some(reason) => Err(EndAllError::NotAllEnded { reason }),
            None => Ok(()),
        }
    }
}

/// The time, in the hand of the test: a look is due when the test says so.
#[derive(Clone, Default)]
struct ByHand {
    due: Arc<Notify>,
    /// Told when the server gave up waiting for the next look.
    given_up: Arc<Notify>,
}

/// Tells that a wait was given up, when it is let go before it is over.
struct Waiting(Option<Arc<Notify>>);

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some(given_up) = self.0.take() {
            given_up.notify_one();
        }
    }
}

impl Ticks for ByHand {
    async fn next(&self) {
        let mut waiting = Waiting(Some(Arc::clone(&self.given_up)));
        self.due.notified().await;
        waiting.0 = None;
    }
}

/// The sessions on a control server of their own, on a Unix socket in a directory of the test's own.
struct Served {
    server: ControlServer,
    client: SessionsClient,
    /// As the daemon has them, which asks without a client.
    sessions: SessionsServer<Told, ByHand>,
    ticks: ByHand,
    handle: SessionsHandle,
    _dir: TempDir,
}

impl Served {
    fn start(context: Told) -> Self {
        let ticks = ByHand::default();
        let dir = TempDir::new().unwrap();
        let socket = dir.path().join("daemon.sock");
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        let sessions =
            SessionsServer::with_ticks(context, RunId::from_random_bits(7), ticks.clone());
        let handle = sessions.handle();
        plane.mount(sessions.clone()).unwrap();
        plane.mount_byte_subject(sessions.clone()).unwrap();
        let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
        let control = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();
        Self {
            server,
            client: SessionsClient::new(control),
            sessions,
            ticks,
            handle,
            _dir: dir,
        }
    }
}

#[tokio::test]
async fn each_operation_asks_the_context_and_answers_what_it_did_or_why_not() {
    let told = Told::default();
    told.change(SessionListChange::SessionChanged {
        session: Box::new(session(SESSION, "one")),
    });
    let served = Served::start(told);
    let client = &served.client;
    let id = || SessionId::from(SESSION);
    let unknown = || SessionId::from("0099aabb");
    let two = SessionName::new("two").unwrap();

    let shown = client.open_terminal(session_of(id())).await.unwrap();
    let not_shown = client.open_terminal(session_of(unknown())).await.unwrap();
    let started = client
        .start_session(StartSession {
            directory: "/work".into(),
            place: None,
            name: Some(SessionName::new("notes").unwrap()),
            prompt: None,
            command: None,
        })
        .await
        .unwrap();
    let renamed = client
        .rename_session(RenameSession {
            id: id(),
            name: two.clone(),
        })
        .await
        .unwrap();
    let not_renamed = client
        .rename_session(RenameSession {
            id: unknown(),
            name: two,
        })
        .await
        .unwrap();
    let named = client.set_main_session(SetMainSession { id: id() });
    let named = named.await.unwrap();
    let not_named = client.set_main_session(SetMainSession { id: unknown() });
    let not_named = not_named.await.unwrap();
    let ended = client
        .end_session(EndSession {
            id: id(),
            caller: None,
        })
        .await
        .unwrap();
    let not_ended = client
        .end_session(EndSession {
            id: id(),
            caller: None,
        })
        .await
        .unwrap();

    assert_eq!(shown, Ok(Opened::Shown));
    assert_eq!(not_shown, Err(OpenTerminalError::UnknownSession));
    assert_eq!(started, Ok(session(OTHER, "notes")));
    assert_eq!(renamed.unwrap().name, "two");
    assert_eq!(not_renamed, Err(RenameSessionError::UnknownSession));
    assert_eq!(named.unwrap().role, SessionRole::Main);
    assert_eq!(not_named, Err(SetMainSessionError::UnknownSession));
    assert_eq!(ended.unwrap().name, "two");
    assert_eq!(not_ended, Err(EndSessionError::UnknownSession));
    served.server.stop().await;
}

#[tokio::test]
async fn a_follower_gets_the_list_and_then_what_an_operation_changes() {
    let told = Told::default();
    told.change(SessionListChange::SessionChanged {
        session: Box::new(session(SESSION, "one")),
    });
    let served = Served::start(told);
    let mut stream = served.client.follow().await.unwrap();

    let Ok(StreamMessage::Snapshot(snapshot)) = stream.next().await else {
        panic!("a stream starts with the whole state");
    };
    served
        .client
        .end_session(EndSession {
            id: SessionId::from(SESSION),
            caller: None,
        })
        .await
        .unwrap()
        .unwrap();
    let Ok(StreamMessage::Change(change)) = stream.next().await else {
        panic!("what an operation changes comes next");
    };

    assert_eq!(snapshot.state.sessions, [session(SESSION, "one")]);
    assert_eq!(
        change.change,
        SessionListChange::SessionRemoved {
            id: SessionId::from(SESSION)
        }
    );
    served.server.stop().await;
}

#[tokio::test]
async fn the_daemon_starts_a_session_for_whoever_asked_and_who_follows_hears_of_it() {
    let told = Told::default();
    let served = Served::start(told.clone());
    let mut stream = served.client.follow().await.unwrap();
    let Ok(StreamMessage::Snapshot(_)) = stream.next().await else {
        panic!("a stream starts with the whole state");
    };
    let asked_by = AskedBy::Session {
        id: SessionId::from(SESSION),
        address: None,
    };
    let start = StartSession {
        directory: "/work".into(),
        place: None,
        name: Some(SessionName::new("notes").unwrap()),
        prompt: None,
        command: None,
    };
    let with_agent = StartSessionWithAgent {
        directory: "/work".into(),
        place: None,
        name: None,
        agent: AgentToStart {
            cli: AgentCli::Claude,
            model: None,
            message: None,
        },
    };

    let started = served.sessions.start_session(asked_by.clone(), start).await;
    let Ok(StreamMessage::Change(change)) = soon(stream.next()).await else {
        panic!("what the daemon starts comes next");
    };
    let refused = served
        .sessions
        .start_session_with_agent(asked_by.clone(), with_agent)
        .await;

    let notes = session(OTHER, "notes");
    assert_eq!(started, Ok(notes.clone()));
    assert_eq!(
        change.change,
        SessionListChange::SessionChanged {
            session: Box::new(notes)
        }
    );
    assert_eq!(*told.asked_by.lock().unwrap(), [asked_by]);
    let reason = "no agent is started here".to_owned();
    assert_eq!(refused, Err(StartSessionError::NotStarted { reason }));
}

#[tokio::test]
async fn whoever_ends_a_session_from_inside_a_terminal_is_told_to_the_context() {
    let told = Told::default();
    told.change(started_elsewhere());
    let served = Served::start(told.clone());
    let caller = Caller {
        terminal: TerminalName::new("one").unwrap(),
        lobby: Lobby {
            command: "komrade session pick".to_owned(),
            directory: "/home/tom".into(),
        },
    };

    let ended = served
        .client
        .end_session(EndSession {
            id: SessionId::from(SESSION),
            caller: Some(caller.clone()),
        })
        .await
        .unwrap();

    assert_eq!(ended, Ok(session(SESSION, "one")));
    assert_eq!(*told.caller.lock().unwrap(), Some(caller));
    served.server.stop().await;
}

#[tokio::test]
async fn sessions_are_pruned_and_a_terminal_is_started_shown_and_read() {
    let told = Told::default();
    let state = |state, id: &str| SessionListChange::SessionChanged {
        session: Box::new(Session {
            state,
            ..session(id, id)
        }),
    };
    told.change(state(TerminalState::Down, SESSION));
    told.change(state(TerminalState::Gone, OTHER));
    let served = Served::start(told);
    let client = &served.client;
    let show = |name: &str| OpenTerminal {
        of: TerminalOf::Terminal {
            name: TerminalName::new(name).unwrap(),
        },
        client: Some(ClientName::new("/dev/ttys004").unwrap()),
    };
    let read = |terminal: &str| ReadTerminal {
        terminal: TerminalName::new(terminal).unwrap(),
    };

    let pruned = client
        .prune_sessions(PruneSessions {
            ids: vec![SessionId::from(OTHER)],
        })
        .await
        .unwrap();
    let started = client
        .start_terminal(StartTerminal {
            id: SessionId::from(SESSION),
        })
        .await
        .unwrap();
    let shell = client
        .start_shell(StartShell {
            directory: "/work".into(),
        })
        .await
        .unwrap();
    let shown = client.open_terminal(show("notes")).await.unwrap();
    let not_shown = client.open_terminal(show("gone")).await.unwrap();
    let screen = client.read_terminal(read("notes")).await.unwrap();
    let not_read = client.read_terminal(read("gone")).await.unwrap();

    assert_eq!(pruned.unwrap().sessions[0].id, SessionId::from(OTHER));
    assert_eq!(
        started,
        Ok(StartedTerminal {
            outcome: TerminalOutcome::Started,
            session: session(SESSION, SESSION),
        })
    );
    assert_eq!(shell.unwrap().terminal, "/work");
    assert_eq!(shown, Ok(Opened::Shown));
    assert_eq!(not_shown, Err(OpenTerminalError::UnknownTerminal));
    assert_eq!(screen.unwrap().text, "$ ls\n");
    assert_eq!(not_read, Err(ReadTerminalError::UnknownTerminal));
    served.server.stop().await;
}

#[tokio::test]
async fn what_a_terminal_shows_and_runs_looks_at_no_session_also_while_somebody_follows() {
    let told = Told::default();
    let served = Served::start(told.clone());
    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();

    for _ in 0..3 {
        let read = ReadTerminal {
            terminal: TerminalName::new("notes").unwrap(),
        };
        served.client.read_terminal(read).await.unwrap().unwrap();
    }
    for (id, running) in [
        (SESSION, Ok(Running::AProgram)),
        ("nowhere", Err(WhatRunsError::UnknownSession)),
    ] {
        let id = SessionId::from(id);
        assert_eq!(
            served.client.what_runs(WhatRuns { id }).await.unwrap(),
            running
        );
    }

    assert_eq!(*told.looks.borrow(), 1);
    served.server.stop().await;
}

#[tokio::test]
async fn what_an_agent_does_is_published_when_it_is_news_and_looked_at_only_then() {
    let told = Told::default();
    told.change(started_elsewhere());
    let served = Served::start(told.clone());
    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();
    let works = ReportAgent {
        session: SessionId::from(SESSION),
        cli: AgentCli::Claude,
        run: "one".to_owned(),
        process: None,
        at: Timestamp::UNIX_EPOCH,
        order: 1,
        conversation: None,
        wants: None,
        event: AgentEvent::Became {
            status: AgentState::Working,
            who: Speaker::Agent,
        },
    };

    let mut reported = Vec::new();
    for _ in 0..3 {
        let report = served.client.report_agent(works.clone()).await;
        reported.push(report.unwrap().unwrap());
    }

    let Ok(StreamMessage::Change(change)) = stream.next().await else {
        panic!("what the agent does is published");
    };
    let SessionListChange::SessionChanged { session } = change.change else {
        panic!("it is about the session");
    };
    assert_eq!(session.agent.unwrap().status, AgentState::Working);
    assert_eq!(
        reported,
        [Reported::Changed, Reported::Unchanged, Reported::Unchanged]
    );
    assert_eq!(*told.looks.borrow(), 2);
    served.server.stop().await;
}

/// A session that another process started.
fn started_elsewhere() -> SessionListChange {
    SessionListChange::SessionChanged {
        session: Box::new(session(SESSION, "one")),
    }
}

#[tokio::test]
async fn what_another_process_did_comes_with_the_next_look_and_a_look_that_finds_nothing_says_nothing()
 {
    let told = Told::default();
    let served = Served::start(told.clone());
    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();

    served.ticks.due.notify_one();
    told.looked(2).await;
    told.change(started_elsewhere());
    served.ticks.due.notify_one();

    let Ok(StreamMessage::Change(change)) = stream.next().await else {
        panic!("a look sees what changed");
    };
    assert_eq!(change.change, started_elsewhere());
    assert_eq!(change.revision, Revision::INITIAL.next());
    served.server.stop().await;
}

#[tokio::test]
async fn what_cannot_be_read_takes_nothing_off_the_list() {
    let told = Told::default();
    told.change(started_elsewhere());
    let scratch = Terminal {
        name: "scratch".to_owned(),
        place: Place::Free,
        directory: "/work".into(),
        started_by: StartedBy::NotKnown,
        is_shell: false,
        attached: false,
        windows: Vec::new(),
    };
    told.change(SessionListChange::TerminalsChanged {
        terminals: vec![scratch.clone()],
    });
    let served = Served::start(told.clone());
    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();

    told.fail(Fails::Records);
    served.ticks.due.notify_one();
    told.looked(2).await;
    told.fail(Fails::Tmux);
    served.ticks.due.notify_one();
    let Ok(StreamMessage::Change(change)) = stream.next().await else {
        panic!("the states are other ones");
    };
    let mut again = served.client.follow().await.unwrap();
    let Ok(StreamMessage::Snapshot(snapshot)) = again.next().await else {
        panic!("a stream starts with the whole state");
    };

    let unknown = Session {
        state: TerminalState::Unknown,
        ..session(SESSION, "one")
    };
    assert_eq!(
        change.change,
        SessionListChange::SessionChanged {
            session: Box::new(unknown.clone())
        }
    );
    assert_eq!(snapshot.state.sessions, [unknown]);
    assert_eq!(snapshot.state.terminals, [scratch]);
    served.server.stop().await;
}

#[tokio::test]
async fn a_terminal_that_a_client_shows_now_or_that_has_another_window_is_published() {
    let told = Told::default();
    let scratch = |attached, windows| SessionListChange::TerminalsChanged {
        terminals: vec![Terminal {
            name: "v0.13".to_owned(),
            place: Place::Free,
            directory: "/work".into(),
            started_by: StartedBy::NotKnown,
            is_shell: false,
            attached,
            windows,
        }],
    };
    told.change(scratch(false, Vec::new()));
    let served = Served::start(told.clone());
    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();
    let vim = Window {
        index: 0,
        name: "vim".to_owned(),
        active: true,
    };

    for changed in [scratch(true, Vec::new()), scratch(true, vec![vim])] {
        told.change(changed.clone());
        served.ticks.due.notify_one();
        let Ok(StreamMessage::Change(change)) = stream.next().await else {
            panic!("the terminal is another one");
        };
        assert_eq!(change.change, changed);
    }
    served.server.stop().await;
}

#[tokio::test]
async fn one_look_waits_for_the_one_before_it() {
    let told = Told::default();
    let served = Served::start(told.clone());
    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();
    let end = || {
        served.client.end_session(EndSession {
            id: SessionId::from(SESSION),
            caller: None,
        })
    };

    served.ticks.due.notify_one();
    let (first, second, third) = tokio::join!(end(), end(), end());
    told.looked(5).await;

    assert!(first.is_ok() && second.is_ok() && third.is_ok());
    assert!(!told.overlapped.load(Ordering::SeqCst));
    served.server.stop().await;
}

#[tokio::test]
async fn a_look_that_panics_ends_the_stream_and_no_session_is_opened_any_more() {
    let told = Told::default();
    let served = Served::start(told.clone());
    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();

    told.fail(Fails::Everything);
    served.ticks.due.notify_one();
    let ended = stream.next().await.unwrap_err();
    told.fail(Fails::Nothing);
    let mut again = served.client.follow().await.unwrap();
    let refused = again.next().await.unwrap_err();
    let opened = served
        .client
        .open_terminal(session_of(SessionId::from(SESSION)))
        .await;

    for error in [ended, refused] {
        assert!(matches!(*error, StreamError::Closed { .. }), "{error:?}");
    }
    assert!(matches!(
        *opened.unwrap_err(),
        SendError::Unavailable { .. }
    ));
    served.server.stop().await;
}

#[tokio::test]
async fn nothing_looks_at_the_sessions_while_nobody_follows() {
    let told = Told::default();
    let served = Served::start(told.clone());
    let end = || {
        served.client.end_session(EndSession {
            id: SessionId::from(SESSION),
            caller: None,
        })
    };
    end().await.unwrap().unwrap_err();
    assert_eq!(*told.looks.borrow(), 0);

    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();
    drop(stream);
    served.ticks.given_up.notified().await;

    end().await.unwrap().unwrap_err();
    assert_eq!(*told.looks.borrow(), 1);
    served.server.stop().await;
}

#[tokio::test]
async fn what_the_sessions_are_told_of_workspaces_is_done_in_order_and_who_follows_hears_of_it() {
    let told = Told::default();
    let served = Served::start(told.clone());
    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();
    let workspace: WorkspaceAddress = "kp/login".parse().unwrap();
    let directory = Path::new("/git/kp/login");
    // Somebody typed `tmux` meanwhile, and the look after what is told finds it.
    told.change(SessionListChange::SessionChanged {
        session: Box::new(session(OTHER, "terminal")),
    });

    let place = Place::Workspace {
        workspace: workspace.clone(),
    };
    let places = BTreeMap::from([(directory.to_path_buf(), place)]);
    served.handle.state_places(places);
    let places = BTreeMap::from([(directory.to_path_buf(), Place::Free)]);
    let going = vec![directory.to_path_buf()];
    let caller = Caller {
        terminal: TerminalName::new("kp/login/terminal").unwrap(),
        lobby: Lobby {
            command: "komrade session pick".to_owned(),
            directory: "/home/me".into(),
        },
    };
    let vacated = served
        .handle
        .vacate(
            AskedBy::Me,
            &workspace,
            places,
            going,
            WhileWorking::Named([OTHER.into()].into()),
            Some(caller.clone()),
        )
        .await;
    let told_of = told.caller.lock().unwrap().clone();
    *told.stays.lock().unwrap() = Some("tmux did not answer".to_owned());
    let left = served
        .handle
        .vacate(
            AskedBy::Me,
            &workspace,
            BTreeMap::new(),
            vec![],
            WhileWorking::Named(BTreeSet::new()),
            None,
        )
        .await;
    let Ok(StreamMessage::Change(change)) = stream.next().await else {
        panic!("a session that is there is on the list");
    };

    assert_eq!(vacated, Ok(()));
    assert_eq!(*told.asked_by.lock().unwrap(), [AskedBy::Me, AskedBy::Me]);
    assert_eq!(told_of, Some(caller));
    assert_eq!(
        left,
        Err(EndAllError::NotAllEnded {
            reason: "tmux did not answer".to_owned()
        })
    );
    assert_eq!(
        change.change,
        SessionListChange::SessionChanged {
            session: Box::new(session(OTHER, "terminal"))
        }
    );
    assert_eq!(
        *told.of_workspaces.lock().unwrap(),
        [
            "1 places",
            "end kp/login, 1 places, [\"/git/kp/login\"], e5f6a7b8 while it works",
            "end kp/login, 0 places, []",
        ]
    );
    served.server.stop().await;
}

#[tokio::test]
async fn no_session_ends_for_somebody_who_stopped_waiting_and_the_next_one_is_answered() {
    let told = Told::default();
    let served = Served::start(told.clone());
    let [late, queued, again]: [WorkspaceAddress; 3] =
        ["kp/late", "kp/queued", "kp/again"].map(|address| address.parse().unwrap());
    let soon = Duration::from_millis(50);
    let vacate = |workspace| {
        served.handle.vacate(
            AskedBy::Me,
            workspace,
            BTreeMap::new(),
            vec![],
            WhileWorking::Named(BTreeSet::new()),
            None,
        )
    };

    let hanging = told.hanging.lock().await;
    // The first is being done when its time runs out.
    let first = tokio::time::timeout(soon, vacate(&late)).await;
    // The second waits for the places, which hang, and is not begun.
    served.handle.state_places(BTreeMap::new());
    let second = tokio::time::timeout(soon, vacate(&queued)).await;
    drop(hanging);
    let third = vacate(&again).await;

    assert!(first.is_err() && second.is_err());
    assert_eq!(third, Ok(()));
    assert_eq!(
        *told.of_workspaces.lock().unwrap(),
        ["0 places", "end kp/again, 0 places, []"]
    );
    served.server.stop().await;
}

#[tokio::test]
async fn a_place_that_was_not_kept_is_said_and_tried_again_until_it_is() {
    let told = Told::default();
    *told.fails_to_keep.lock().unwrap() = 1;
    let served = Served::start(told.clone());
    let workspace: WorkspaceAddress = "kp/login".parse().unwrap();

    let enrolled = served
        .handle
        .enroll(&workspace, Path::new("/git/kp/login"))
        .await;
    // Nothing more is told: it is tried again by itself, and once more when that failed.
    let kept = async {
        while told.of_workspaces.lock().unwrap().len() < 3 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let in_time = tokio::time::timeout(Duration::from_secs(10), kept).await;

    assert!(enrolled.is_err());
    assert!(in_time.is_ok());
    assert_eq!(
        *told.of_workspaces.lock().unwrap(),
        ["enroll kp/login at /git/kp/login", "keep", "keep"]
    );
    served.server.stop().await;
}

fn view(columns: u16, rows: u16, sizing: Sizing) -> TerminalView {
    TerminalView {
        size: TerminalSize::new(columns, rows).unwrap(),
        sizing,
    }
}

/// One session, which stands as `state` says.
fn with_one(state: TerminalState) -> Told {
    let told = Told::default();
    let session = Session {
        state,
        ..session(SESSION, "one")
    };
    told.change(SessionListChange::SessionChanged {
        session: Box::new(session),
    });
    told
}

#[tokio::test]
async fn the_terminal_of_a_session_draws_takes_keys_and_changes_its_size_while_it_is_followed() {
    let told = with_one(TerminalState::Live);
    let served = Served::start(told.clone());
    let attaches = &told.attaches;

    let behind = view(80, 24, Sizing::GivesWay);
    let following = served.client.follow_terminal(SESSION.into(), behind);
    let (mut reader, mut writer) = soon(following).await.unwrap();
    attaches.told_all(1).await;
    attaches.draw(Output::Bytes(b"$ ".to_vec()));
    let drawn = soon(reader.next()).await.unwrap();
    soon(writer.write(b"ls\r")).await.unwrap();
    for next in [
        view(100, 30, Sizing::GivesWay),
        view(120, 40, Sizing::Fits),
        view(120, 40, Sizing::Fits),
        view(90, 20, Sizing::Fits),
        view(80, 24, Sizing::GivesWay),
    ] {
        soon(writer.change_view(&next)).await.unwrap();
    }
    attaches.told_all(9).await;
    attaches.draw(Output::Ended(TerminalEnd::Detached));
    let end = soon(reader.next()).await.unwrap();

    assert_eq!(drawn, Received::Bytes(b"$ ".to_vec()));
    assert_eq!(
        attaches.told(),
        [
            "attach 80x24 GivesWay",
            "type ls\r",
            "resize 100x30",
            "resize 120x40",
            "Fits",
            // The same view once more takes the size back.
            "Fits",
            "resize 90x20",
            "GivesWay",
            "resize 80x24",
        ]
    );
    assert_eq!(end, Received::Ended(TerminalEnd::Detached));
    attaches.all_let_go().await;
    served.server.stop().await;
}

#[tokio::test]
async fn a_terminal_is_let_go_of_while_either_half_waits() {
    let told = with_one(TerminalState::Live);
    let served = Served::start(told.clone());
    let attaches = &told.attaches;
    let follow = || {
        let front = view(80, 24, Sizing::Fits);
        served.client.follow_terminal(SESSION.into(), front)
    };

    // Nothing is drawn, so what comes next is waited for when the follower leaves.
    let halves = soon(follow()).await.unwrap();
    attaches.told_all(1).await;
    drop(halves);
    attaches.all_let_go().await;

    // What was typed is not taken when the session ends.
    let (mut reader, mut writer) = soon(follow()).await.unwrap();
    soon(writer.write(b"hang")).await.unwrap();
    attaches.told_all(3).await;
    attaches.draw(Output::Ended(TerminalEnd::SessionEnded));
    let end = soon(reader.next()).await.unwrap();

    assert_eq!(end, Received::Ended(TerminalEnd::SessionEnded));
    attaches.all_let_go().await;
    served.server.stop().await;
}

#[tokio::test]
async fn a_terminal_that_cannot_be_followed_says_why() {
    let not_shown = TerminalEnd::NotShown {
        reason: "tmux hangs".to_owned(),
        lasts: Lasts::ForNow,
    };
    for (state, why) in [
        (TerminalState::Down, TerminalEnd::SessionEnded),
        (TerminalState::Unknown, not_shown),
    ] {
        let served = Served::start(with_one(state));
        let front = view(80, 24, Sizing::Fits);

        let following = served.client.follow_terminal(SESSION.into(), front);
        let (mut reader, _writer) = soon(following).await.unwrap();
        let end = soon(reader.next()).await.unwrap();
        // The stream is taken before the session is looked for, so either call may be the one that says it.
        let unknown = async {
            let following = served.client.follow_terminal(OTHER.into(), front);
            let (mut reader, _writer) = following.await?;
            reader.next().await
        };
        let unknown = soon(unknown).await.unwrap_err();

        assert_eq!(end, Received::Ended(why));
        assert!(
            matches!(&*unknown, SubjectStreamError::NotKnown),
            "{unknown:?}"
        );
        served.server.stop().await;
    }
}
