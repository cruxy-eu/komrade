//! The daemon on this machine, as the commands that need it reach it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Args;
use komrade_api_client::{ApiClient, RequestError};
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError, StreamError};
use komrade_dirs::KomradeDirs;
use komrade_fleet_client::{Directory, FleetClient};
use komrade_machine::prelude::*;
use komrade_review_client::ReviewClient;
use komrade_sessions_client::{SessionList, SessionsClient};
use komrade_workspaces_client::{Tree, WorkspacesClient};

use crate::cmd::CmdError;

/// The socket of the daemon that a command speaks to: `socket`, or the default one.
pub fn daemon_socket(socket: Option<PathBuf>) -> Result<PathBuf, CmdError> {
    socket
        .or_else(|| {
            KomradeDirs::from_env()
                .ok()
                .map(|dirs| dirs.socket("daemon"))
        })
        .ok_or_raise(|| CmdError::failed("No location for the daemon socket; pass --socket"))
}

/// That no daemon listens on `socket`, in words.
pub fn no_daemon(socket: &Path) -> CmdError {
    CmdError::failed(format!(
        "No komrade daemon running (nothing listening on {}). Start one with `komrade daemon`.",
        socket.display()
    ))
}

/// That the daemon on `socket` was asked to do something and gave no answer, in words.
pub fn unanswered(socket: &Path) -> CmdError {
    CmdError::failed(format!(
        "The daemon on {} gave no answer in time, or stopped before it did. What you asked may have been done, or may \
         still be: look before you ask again.",
        socket.display()
    ))
}

/// That the daemon on `socket` does not say how things stand, in words. Nothing was asked of it.
pub fn silent(socket: &Path) -> CmdError {
    CmdError::failed(format!(
        "The daemon on {} listens, and does not answer. Nothing was done. Its log may say why.",
        socket.display()
    ))
}

/// Where the daemon of a command listens.
#[derive(Args, Clone, Default)]
pub struct SocketArgs {
    /// The daemon's Unix socket [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,
}

impl From<Option<PathBuf>> for SocketArgs {
    fn from(socket: Option<PathBuf>) -> Self {
        Self { socket }
    }
}

/// How long an operation on worktrees may take: the daemon searches directories, asks a forge whether a branch was
/// merged, and removes worktrees, which are as slow as the disk and the network.
const WORKTREES_TIMEOUT: Duration = Duration::from_hours(1);

/// How long an open stream may bring nothing, not even the ping that a daemon sends every fifteen seconds, before the
/// daemon counts as one that hangs.
const SILENCE_LIMIT: Duration = Duration::from_secs(45);

/// The control plane of the daemon on this machine. A clone shares its connections.
#[derive(Clone)]
pub struct ControlPlane {
    control: ControlClient,
    /// Waits as long as an operation on worktrees takes.
    patient: ControlClient,
    socket: PathBuf,
}

impl ControlPlane {
    /// That of the daemon listening on the socket of `args`, or on the default socket.
    pub fn at(args: SocketArgs) -> Result<Self, CmdError> {
        let socket = daemon_socket(args.socket)?;
        let configuration = ControlClientConfiguration {
            silence_limit: Some(SILENCE_LIMIT),
            ..ControlClientConfiguration::new(socket.clone())
        };
        let failed = || CmdError::failed("Failed to create the client of the daemon");
        let patient = ControlClient::new(ControlClientConfiguration {
            request_timeout: WORKTREES_TIMEOUT,
            ..configuration.clone()
        })
        .or_raise(failed)?;
        let control = ControlClient::new(configuration).or_raise(failed)?;
        Ok(Self {
            control,
            patient,
            socket,
        })
    }

    pub fn sessions(&self) -> SessionsClient {
        SessionsClient::new(self.control.clone())
    }

    /// The sessions, for an operation that makes or removes a worktree.
    pub fn patient_sessions(&self) -> SessionsClient {
        SessionsClient::new(self.patient.clone())
    }

    pub fn fleet(&self) -> FleetClient {
        FleetClient::new(self.control.clone())
    }

    pub fn review(&self) -> ReviewClient {
        ReviewClient::new(self.control.clone())
    }

    pub fn workspaces(&self) -> WorkspacesClient {
        WorkspacesClient::new(self.control.clone())
    }

    /// The workspaces, for an operation on worktrees.
    pub fn patient_workspaces(&self) -> WorkspacesClient {
        WorkspacesClient::new(self.patient.clone())
    }

    /// The sessions of this machine, as they are now.
    pub async fn session_list(&self) -> Result<SessionList, CmdError> {
        let list = self.sessions().list().await;
        list.map_err(|error| self.unread(&error).into())
    }

    /// The factories and the projects, as they are now.
    pub async fn fleet_directory(&self) -> Result<Directory, CmdError> {
        let directory = self.fleet().directory().await;
        directory.map_err(|error| self.unread(&error).into())
    }

    /// The workspaces, as they are now.
    pub async fn tree(&self) -> Result<Tree, CmdError> {
        let tree = self.workspaces().tree().await;
        tree.map_err(|error| self.unread(&error).into())
    }

    /// Why the daemon gave no answer of its own, in words.
    pub fn unsent(&self, error: &SendError) -> CmdError {
        match error {
            SendError::Unreachable => no_daemon(&self.socket),
            SendError::Unanswered { .. } => unanswered(&self.socket),
            SendError::NotServed { .. } => older_daemon(),
            SendError::Unavailable { feature } => not_running(feature),
            error => CmdError::failed(error.to_string()),
        }
    }

    /// Why the daemon gave no answer of its own to an operation that changes nothing, in words.
    pub fn unread_answer(&self, error: &SendError) -> CmdError {
        match error {
            SendError::Unanswered { .. } => silent(&self.socket),
            error => self.unsent(error),
        }
    }

    /// Why the live state could not be read, in words.
    pub fn unread(&self, error: &StreamError) -> CmdError {
        match error {
            StreamError::Unreachable => no_daemon(&self.socket),
            StreamError::Unanswered => silent(&self.socket),
            StreamError::NotServed { .. } => older_daemon(),
            StreamError::Unreadable => other_daemon(),
            error => CmdError::failed(error.to_string()),
        }
    }
}

fn older_daemon() -> CmdError {
    CmdError::failed(
        "The daemon is older than this command and does not serve it. Start it again with this komrade.",
    )
}

/// The live state of a daemon from before it had one is empty, which reads as none.
fn other_daemon() -> CmdError {
    CmdError::failed(
        "The daemon is older than this command, or of another version, and they do not read each other. Start it again \
         with this komrade.",
    )
}

fn not_running(feature: &str) -> CmdError {
    CmdError::failed(format!(
        "The daemon runs, but its {feature} do not. Its log says why."
    ))
}

pub struct LocalDaemon {
    pub client: ApiClient,
    socket: PathBuf,
}

impl LocalDaemon {
    /// The daemon listening on `socket`, or on the default socket.
    pub fn at(socket: Option<PathBuf>) -> Result<Self, CmdError> {
        let socket = daemon_socket(socket)?;
        let client = ApiClient::unix(&socket)
            .or_raise(|| CmdError::failed("Failed to create API client"))?;
        Ok(Self { client, socket })
    }

    /// What the daemon answered. That no daemon is running is said as
    /// such; anything else that went wrong is `failed`.
    pub fn answer<T, E>(
        &self,
        answer: std::result::Result<T, RequestError<E>>,
        failed: &str,
    ) -> Result<T, CmdError>
    where
        E: std::error::Error + Send + Sync + 'static,
    {
        match answer {
            Ok(answer) => Ok(answer),
            Err(RequestError::Transport(e)) if e.is_connect() => {
                bail!(no_daemon(&self.socket))
            }
            Err(e) => Err(e).or_raise(|| CmdError::failed(failed)),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, Mutex};

    use komrade_control_api::{AnyOperation, Feature, Revision, RunId, Snapshot};
    use komrade_control_server::{
        ControlPlane as Served, ControlServer, ControlServerConfiguration, FeatureServer,
        Publisher, Reply, SnapshotError,
    };
    use serde::{Deserialize, Serialize};
    use tokio::net::UnixListener;

    use super::*;

    /// What `work` comes to, which a daemon of a test does at once. A command waits an hour for an operation on
    /// worktrees, and a test does not.
    pub(crate) async fn soon<T>(work: impl Future<Output = T>) -> T {
        let limit = Duration::from_secs(20);
        let done = tokio::time::timeout(limit, work).await;
        done.expect("the daemon of the test answers in time")
    }

    /// The sessions as a daemon had them before they had a live state.
    pub(crate) struct SessionsOfBefore;

    impl Feature for SessionsOfBefore {
        const NAME: &'static str = "sessions";
        type Operation = OperationOfBefore;
        type State = Nothing;
        type Change = ();
    }

    #[derive(Debug, Serialize, Deserialize)]
    pub(crate) struct Nothing {}

    /// It leaves out the fields that it does not know, as every daemon does.
    #[derive(Debug, Deserialize)]
    #[serde(tag = "operation", rename_all = "kebab-case")]
    pub(crate) enum OperationOfBefore {
        StartSession {},
        EndSession {},
    }

    impl AnyOperation for OperationOfBefore {
        const NAMES: &'static [&'static str] = &["start-session", "end-session"];
    }

    /// An older daemon, and what it was asked to do.
    #[derive(Clone, Default)]
    pub(crate) struct OlderDaemon {
        asked: Arc<Mutex<Vec<String>>>,
        publisher: Arc<Publisher<()>>,
    }

    impl FeatureServer for OlderDaemon {
        type Feature = SessionsOfBefore;

        async fn carry_out(&self, operation: OperationOfBefore) -> Reply {
            self.asked.lock().unwrap().push(format!("{operation:?}"));
            panic!("an older daemon was asked {operation:?}")
        }

        async fn snapshot(&self) -> exn::Result<Snapshot<Nothing>, SnapshotError> {
            Ok(Snapshot {
                run: RunId::from_random_bits(1),
                revision: Revision::INITIAL,
                state: Nothing {},
            })
        }

        fn publisher(&self) -> &Publisher<()> {
            &self.publisher
        }

        fn followers_changed(&self, _: usize) {}
    }

    impl OlderDaemon {
        /// Listens on `socket` for as long as the server is held.
        pub(crate) fn listen(&self, socket: &Path) -> ControlServer {
            let mut plane = Served::new(ControlServerConfiguration::default());
            plane.mount(self.clone()).unwrap();
            ControlServer::start(plane, UnixListener::bind(socket).unwrap())
        }

        pub(crate) fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }
    }

    pub(crate) fn at(socket: &Path) -> SocketArgs {
        SocketArgs {
            socket: Some(socket.into()),
        }
    }

    #[test]
    fn why_a_daemon_did_not_answer_is_said_apart() {
        let daemon = ControlPlane::at(at(Path::new("/run/k.sock"))).unwrap();
        let said = |error| daemon.unsent(&error).to_string();
        let feature = "workspaces";
        let operation = "adopt-worktree";

        let older = said(SendError::NotServed { feature, operation });
        let without = said(SendError::Unavailable { feature });
        let none = said(SendError::Unreachable);
        let unanswered = said(SendError::Unanswered { feature, operation });

        assert!(older.starts_with("The daemon is older"), "{older}");
        assert!(
            without.starts_with("The daemon runs, but its workspaces"),
            "{without}"
        );
        assert!(none.starts_with("No komrade daemon running"), "{none}");
        assert!(unanswered.contains("may have been done"), "{unanswered}");
        let read = daemon.unread_answer(&SendError::Unanswered { feature, operation });
        assert!(read.to_string().contains("Nothing was done"), "{read}");
        let none_to_read = daemon.unread_answer(&SendError::Unreachable);
        assert_eq!(none_to_read.to_string(), none);
        assert_eq!(daemon.unread(&StreamError::Unreachable).to_string(), none);
        let silent = daemon.unread(&StreamError::Unanswered).to_string();
        assert!(silent.contains("does not answer"), "{silent}");
    }

    #[tokio::test]
    async fn a_daemon_from_before_the_list_is_said_to_be_older_and_not_to_have_no_session() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _server = OlderDaemon::default().listen(&socket);

        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let list = soon(daemon.session_list()).await;

        let said = list.unwrap_err().to_string();
        assert!(said.starts_with("The daemon is older"), "{said}");
    }
}
