//! The sessions on a control server of their own, spoken to through their client, as the desktop app does.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use komrade_control_api::{Revision, RunId};
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError, StreamError};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_kernel::WorkspaceAddress;
use komrade_sessions_client::{
    Caller, ClientName, EndSession, EndSessionError, Lobby, OpenTerminal, OpenTerminalError,
    Opened, Place, PruneSessions, PruneSessionsError, Pruned, ReadTerminal, ReadTerminalError,
    RenameSession, RenameSessionError, Screen, Session, SessionId, SessionList, SessionListChange,
    SessionName, SessionsClient, StartSession, StartSessionError, StartShell, StartShellError,
    StartTerminal, StartTerminalError, StartedShell, StartedTerminal, StreamMessage, Terminal,
    TerminalName, TerminalOf, TerminalOutcome, TerminalState, Timestamp, Window,
};
use komrade_sessions_server::{
    EndAllError, KeepPlacesError, ListSessionsError, SessionsContext, SessionsHandle, SessionsSeen,
    SessionsServer, TerminalsSeen, Ticks,
};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::sync::{Notify, watch};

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
    }
}

/// Opening the session `id` in the client that I used last.
fn session_of(id: SessionId) -> OpenTerminal {
    OpenTerminal {
        of: TerminalOf::Session { id },
        client: None,
    }
}

/// Sessions in a list, which a test changes behind the back of the server, as the CLI does.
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
    /// Whoever holds it holds up whatever it is told of the workspaces.
    hanging: Arc<tokio::sync::Mutex<()>>,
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

    async fn start(&self, start: StartSession) -> Result<Session, StartSessionError> {
        let name = start.name.ok_or_else(|| StartSessionError::NotStarted {
            reason: "no name".to_owned(),
        })?;
        let session = session(OTHER, name.as_str());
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

    async fn end(&self, end: EndSession) -> Result<Session, EndSessionError> {
        let EndSession { id, caller, .. } = end;
        *self.caller.lock().unwrap() = caller;
        let held = self.find(&id).ok_or(EndSessionError::UnknownSession)?;
        self.change(SessionListChange::SessionRemoved { id });
        Ok(held)
    }

    async fn prune(&self, ids: Vec<SessionId>) -> Result<Pruned, PruneSessionsError> {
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

    async fn end_all_of(
        &self,
        workspace: WorkspaceAddress,
        places: BTreeMap<PathBuf, Place>,
        going: Vec<PathBuf>,
        caller: Option<Caller>,
    ) -> Result<(), EndAllError> {
        *self.caller.lock().unwrap() = caller;
        let _hanging = self.hanging.lock().await;
        let told = format!("end {workspace}, {} places, {going:?}", places.len());
        self.of_workspaces.lock().unwrap().push(told);
        match self.stays.lock().unwrap().clone() {
            Some(reason) => Err(EndAllError { reason }),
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
        plane.mount(sessions).unwrap();
        let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
        let control = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();
        Self {
            server,
            client: SessionsClient::new(control),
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
            worktree: None,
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
    let ended = client
        .end_session(EndSession {
            id: id(),
            caller: None,
            worktree: None,
        })
        .await
        .unwrap();
    let not_ended = client
        .end_session(EndSession {
            id: id(),
            caller: None,
            worktree: None,
        })
        .await
        .unwrap();

    assert_eq!(shown, Ok(Opened::Shown));
    assert_eq!(not_shown, Err(OpenTerminalError::UnknownSession));
    assert_eq!(started, Ok(session(OTHER, "notes")));
    assert_eq!(renamed.unwrap().name, "two");
    assert_eq!(not_renamed, Err(RenameSessionError::UnknownSession));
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
            worktree: None,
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
            worktree: None,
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
async fn reading_a_terminal_looks_at_no_session_also_while_somebody_follows() {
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

    assert_eq!(*told.looks.borrow(), 1);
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
            worktree: None,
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
            worktree: None,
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

    let place = Place::Workspace {
        workspace: workspace.clone(),
    };
    let places = BTreeMap::from([(directory.to_path_buf(), place.clone())]);
    served.handle.state_places(places);
    served.handle.start_first(StartSession {
        directory: directory.to_path_buf(),
        place: Some(place),
        name: Some(SessionName::new("terminal").unwrap()),
        prompt: None,
        worktree: None,
    });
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
        .vacate(&workspace, places, going, Some(caller.clone()))
        .await;
    let told_of = told.caller.lock().unwrap().clone();
    *told.stays.lock().unwrap() = Some("tmux did not answer".to_owned());
    let left = served
        .handle
        .vacate(&workspace, BTreeMap::new(), vec![], None)
        .await;
    let Ok(StreamMessage::Change(change)) = stream.next().await else {
        panic!("a session that was started is on the list");
    };

    assert_eq!(vacated, Ok(()));
    assert_eq!(told_of, Some(caller));
    assert_eq!(
        left,
        Err(EndAllError {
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
            "end kp/login, 1 places, [\"/git/kp/login\"]",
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
        served
            .handle
            .vacate(workspace, BTreeMap::new(), vec![], None)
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
