//! The sessions on a control server of their own, spoken to through their client, as the desktop app does.

use std::sync::{Arc, Mutex};

use komrade_control_api::RunId;
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_sessions_client::{OpenSession, OpenSessionError, Opened, SessionId, SessionsClient};
use komrade_sessions_server::{SessionsContext, SessionsServer};
use tempfile::TempDir;
use tokio::net::UnixListener;

const SESSION: &str = "a1b2c3d4";
const GONE: &str = "e5f6a7b8";

/// Sessions that answer each ID with what they were told, and write down every session they were asked to open.
#[derive(Clone, Default)]
struct Told {
    opened: Arc<Mutex<Vec<SessionId>>>,
}

impl SessionsContext for Told {
    async fn open(&self, id: SessionId) -> Result<Opened, OpenSessionError> {
        self.opened.lock().unwrap().push(id.clone());
        match id.as_str() {
            SESSION => Ok(Opened::Shown),
            GONE => Ok(Opened::Started),
            _ => Err(OpenSessionError::UnknownSession),
        }
    }
}

/// The sessions on a control server of their own, on a Unix socket in a directory of the test's own.
struct Served {
    server: ControlServer,
    client: SessionsClient,
    _dir: TempDir,
}

impl Served {
    fn start(context: Told) -> Self {
        let dir = TempDir::new().unwrap();
        let socket = dir.path().join("daemon.sock");
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane
            .mount(SessionsServer::new(context, RunId::from_random_bits(7)))
            .unwrap();
        let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
        let control = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();
        Self {
            server,
            client: SessionsClient::new(control),
            _dir: dir,
        }
    }
}

#[tokio::test]
async fn opening_a_session_asks_the_context_and_answers_what_it_did_or_why_not() {
    let told = Told::default();
    let served = Served::start(told.clone());
    let open = |id: &str| OpenSession {
        id: SessionId::from(id),
    };

    let shown = served.client.open_session(open(SESSION)).await.unwrap();
    let started = served.client.open_session(open(GONE)).await.unwrap();
    let unknown = served.client.open_session(open("0099aabb")).await.unwrap();

    assert_eq!(shown, Ok(Opened::Shown));
    assert_eq!(started, Ok(Opened::Started));
    assert_eq!(unknown, Err(OpenSessionError::UnknownSession));
    assert_eq!(
        *told.opened.lock().unwrap(),
        [
            SessionId::from(SESSION),
            SessionId::from(GONE),
            SessionId::from("0099aabb")
        ]
    );
    served.server.stop().await;
}
