//! The daemon on this machine, as the commands that need it reach it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Args;
use komrade_api_client::{ApiClient, RequestError};
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError, StreamError};
use komrade_dirs::KomradeDirs;
use komrade_machine::prelude::*;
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

/// The control plane of the daemon on this machine.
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
        let configuration = ControlClientConfiguration::new(socket.clone());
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

    pub fn workspaces(&self) -> WorkspacesClient {
        WorkspacesClient::new(self.patient.clone())
    }

    /// The sessions of this machine, as they are now.
    pub async fn session_list(&self) -> Result<SessionList, CmdError> {
        let list = self.sessions().list().await;
        list.map_err(|error| self.unread(&error).into())
    }

    /// The workspaces, as they are now.
    pub async fn tree(&self) -> Result<Tree, CmdError> {
        let tree = WorkspacesClient::new(self.control.clone()).tree().await;
        tree.map_err(|error| self.unread(&error).into())
    }

    /// Why the daemon gave no answer of its own, in words.
    pub fn unsent(&self, error: &SendError) -> CmdError {
        match error {
            SendError::Unreachable => no_daemon(&self.socket),
            SendError::NotServed { .. } => older_daemon(),
            SendError::Unavailable { feature } => not_running(feature),
            error => CmdError::failed(error.to_string()),
        }
    }

    /// Why the live state could not be read, in words.
    pub fn unread(&self, error: &StreamError) -> CmdError {
        match error {
            StreamError::Unreachable => no_daemon(&self.socket),
            StreamError::NotServed { .. } => older_daemon(),
            error => CmdError::failed(error.to_string()),
        }
    }
}

fn older_daemon() -> CmdError {
    CmdError::failed(
        "The daemon is older than this command and does not serve it. Start it again with this komrade.",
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
mod tests {
    use super::*;

    #[test]
    fn an_older_daemon_and_one_whose_feature_does_not_run_are_said_apart() {
        let socket = Some(PathBuf::from("/run/k.sock"));
        let daemon = ControlPlane::at(SocketArgs { socket }).unwrap();
        let said = |error| daemon.unsent(&error).to_string();
        let feature = "workspaces";

        let older = said(SendError::NotServed {
            feature,
            operation: "adopt-worktree",
        });
        let without = said(SendError::Unavailable { feature });
        let none = said(SendError::Unreachable);

        assert!(older.starts_with("The daemon is older"), "{older}");
        assert!(
            without.starts_with("The daemon runs, but its workspaces"),
            "{without}"
        );
        assert!(none.starts_with("No komrade daemon running"), "{none}");
        assert_eq!(daemon.unread(&StreamError::Unreachable).to_string(), none);
    }
}
