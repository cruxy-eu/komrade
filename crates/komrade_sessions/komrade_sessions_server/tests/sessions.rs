//! The sessions on a control server of their own, spoken to through their client, as the desktop app does.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use komrade_control_api::{Revision, RunId};
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_sessions_client::{
    EndSession, EndSessionError, OpenSession, OpenSessionError, Opened, Place, RenameSession,
    RenameSessionError, Session, SessionId, SessionList, SessionListChange, SessionName,
    SessionsClient, StartSession, StartSessionError, StreamMessage, Terminal, TerminalState,
};
use komrade_sessions_server::{
    ListSessionsError, SessionsContext, SessionsSeen, SessionsServer, TerminalsSeen, Ticks,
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
}

/// What of a look fails.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Fails {
    #[default]
    Nothing,
    Records,
    Tmux,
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
            session: session.clone(),
        });
        Ok(session)
    }

    async fn open(&self, id: SessionId) -> Result<Opened, OpenSessionError> {
        self.find(&id)
            .map(|_| Opened::Shown)
            .ok_or(OpenSessionError::UnknownSession)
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
            session: session.clone(),
        });
        Ok(session)
    }

    async fn end(&self, id: SessionId) -> Result<Session, EndSessionError> {
        let held = self.find(&id).ok_or(EndSessionError::UnknownSession)?;
        self.change(SessionListChange::SessionRemoved { id });
        Ok(held)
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
        plane.mount(sessions).unwrap();
        let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
        let control = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();
        Self {
            server,
            client: SessionsClient::new(control),
            ticks,
            _dir: dir,
        }
    }
}

#[tokio::test]
async fn each_operation_asks_the_context_and_answers_what_it_did_or_why_not() {
    let told = Told::default();
    told.change(SessionListChange::SessionChanged {
        session: session(SESSION, "one"),
    });
    let served = Served::start(told);
    let client = &served.client;
    let id = || SessionId::from(SESSION);
    let unknown = || SessionId::from("0099aabb");
    let two = SessionName::new("two").unwrap();

    let shown = client.open_session(OpenSession { id: id() }).await.unwrap();
    let not_shown = client
        .open_session(OpenSession { id: unknown() })
        .await
        .unwrap();
    let started = client
        .start_session(StartSession {
            directory: "/work".into(),
            place: None,
            name: Some(SessionName::new("notes").unwrap()),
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
    let ended = client.end_session(EndSession { id: id() }).await.unwrap();
    let not_ended = client.end_session(EndSession { id: id() }).await.unwrap();

    assert_eq!(shown, Ok(Opened::Shown));
    assert_eq!(not_shown, Err(OpenSessionError::UnknownSession));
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
        session: session(SESSION, "one"),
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

/// A session that another process started.
fn started_elsewhere() -> SessionListChange {
    SessionListChange::SessionChanged {
        session: session(SESSION, "one"),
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
            session: unknown.clone()
        }
    );
    assert_eq!(snapshot.state.sessions, [unknown]);
    assert_eq!(snapshot.state.terminals, [scratch]);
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
async fn nothing_looks_at_the_sessions_while_nobody_follows() {
    let told = Told::default();
    let served = Served::start(told.clone());
    let end = || {
        served.client.end_session(EndSession {
            id: SessionId::from(SESSION),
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
