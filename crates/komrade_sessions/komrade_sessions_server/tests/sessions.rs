//! The sessions on a control server of their own, spoken to through their client, as the desktop app does.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use komrade_control_api::RunId;
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_sessions_client::{
    EndSession, EndSessionError, OpenSession, OpenSessionError, Opened, Place, RenameSession,
    RenameSessionError, Session, SessionId, SessionList, SessionListChange, SessionName,
    SessionsClient, StartSession, StartSessionError, StreamMessage, TerminalState,
};
use komrade_sessions_server::{ListSessionsError, SessionsContext, SessionsServer};
use tempfile::TempDir;
use tokio::net::UnixListener;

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
    looks: Arc<AtomicUsize>,
}

impl Told {
    fn change(&self, change: SessionListChange) {
        self.list.lock().unwrap().apply(change);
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
    async fn list(&self) -> Result<SessionList, ListSessionsError> {
        self.looks.fetch_add(1, Ordering::SeqCst);
        Ok(self.list.lock().unwrap().clone())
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

/// The sessions on a control server of their own, on a Unix socket in a directory of the test's own.
struct Served {
    server: ControlServer,
    client: SessionsClient,
    _dir: TempDir,
}

impl Served {
    /// The sessions of `context`, which are looked at every `interval` while someone follows.
    fn start(context: Told, interval: Duration) -> Self {
        let dir = TempDir::new().unwrap();
        let socket = dir.path().join("daemon.sock");
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        let sessions =
            SessionsServer::new(context, RunId::from_random_bits(7)).looking_every(interval);
        plane.mount(sessions).unwrap();
        let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
        let control = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();
        Self {
            server,
            client: SessionsClient::new(control),
            _dir: dir,
        }
    }
}

/// So long that no look comes from the clock.
const NEVER: Duration = Duration::from_secs(3600);

const SOON: Duration = Duration::from_millis(10);

#[tokio::test]
async fn each_operation_asks_the_context_and_answers_what_it_did_or_why_not() {
    let told = Told::default();
    told.change(SessionListChange::SessionChanged {
        session: session(SESSION, "one"),
    });
    let served = Served::start(told, NEVER);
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
    let served = Served::start(told, NEVER);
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

#[tokio::test]
async fn what_another_process_did_comes_to_a_follower_by_itself() {
    let told = Told::default();
    let served = Served::start(told.clone(), SOON);
    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();

    let started = SessionListChange::SessionChanged {
        session: session(SESSION, "one"),
    };
    told.change(started.clone());

    let Ok(StreamMessage::Change(change)) = stream.next().await else {
        panic!("a look sees what changed");
    };
    assert_eq!(change.change, started);
    served.server.stop().await;
}

#[tokio::test]
async fn nothing_looks_at_the_sessions_while_nobody_follows() {
    let told = Told::default();
    let served = Served::start(told.clone(), SOON);
    let looks = || told.looks.load(Ordering::SeqCst);
    tokio::time::sleep(SOON * 5).await;
    assert_eq!(looks(), 0);

    let mut stream = served.client.follow().await.unwrap();
    stream.next().await.unwrap();
    while looks() < 3 {
        tokio::time::sleep(SOON).await;
    }
    drop(stream);

    // The server hears that the follower left a moment later. From then on the count stands still.
    let stands_still = async {
        loop {
            let before = looks();
            tokio::time::sleep(SOON * 10).await;
            if looks() == before {
                break;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), stands_still)
        .await
        .expect("the looks end with the last follower");
    served.server.stop().await;
}
