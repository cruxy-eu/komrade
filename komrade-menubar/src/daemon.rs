//! What the menu bar item knows about the daemon, and how it finds out.

use std::path::PathBuf;
use std::time::Duration;

use komrade_api_client::{ApiClient, DaemonActivity};

/// What the menu bar item shows about the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonState {
    /// The daemon keeps its overview fresh.
    Active,
    /// The daemon runs, and refreshes nothing until the overview is read.
    Idle,
    /// No daemon answers.
    Stopped,
}

impl DaemonState {
    /// The SF Symbol shown in the menu bar.
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Active => "k.circle.fill",
            Self::Idle => "k.circle",
            Self::Stopped => "circle.slash",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Active => "komrade daemon is active",
            Self::Idle => "komrade daemon is idle",
            Self::Stopped => "komrade daemon is not running",
        }
    }
}

impl From<DaemonActivity> for DaemonState {
    fn from(activity: DaemonActivity) -> Self {
        match activity {
            DaemonActivity::Active => Self::Active,
            DaemonActivity::Idle => Self::Idle,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("failed to start the runtime: {0}")]
    Runtime(#[source] std::io::Error),
    #[error("failed to build the daemon client: {0}")]
    Client(#[source] reqwest::Error),
}

/// Asks the daemon on a Unix socket for its state.
/// Asking the daemon's health does not count as activity, so the probe never
/// keeps the daemon awake.
pub struct DaemonProbe {
    client: ApiClient,
    runtime: tokio::runtime::Runtime,
}

impl DaemonProbe {
    /// How long the daemon gets to answer before it counts as stopped.
    const TIMEOUT: Duration = Duration::from_secs(1);

    pub fn new(socket: PathBuf) -> Result<Self, ProbeError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(ProbeError::Runtime)?;
        let client = ApiClient::unix(socket).map_err(ProbeError::Client)?;
        Ok(Self { client, runtime })
    }

    /// The daemon's state now. Blocks for at most [`Self::TIMEOUT`].
    pub fn state(&self) -> DaemonState {
        let health = self.runtime.block_on(async {
            tokio::time::timeout(Self::TIMEOUT, self.client.health().check()).await
        });
        match health {
            Ok(Ok(health)) => DaemonState::from(health.activity),
            Ok(Err(_)) | Err(_) => DaemonState::Stopped,
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use axum::{Json, Router, routing::get};
    use komrade_api_client::HealthResponse;
    use std::path::Path;

    /// Serve a health endpoint reporting `activity` on `socket`, from a
    /// thread of its own: the probe blocks the thread it is asked on.
    fn daemon(socket: &Path, activity: DaemonActivity) {
        let socket = socket.to_path_buf();
        let (ready, listening) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                let listener = tokio::net::UnixListener::bind(&socket).unwrap();
                let app = Router::new().route(
                    "/api/health",
                    get(move || async move {
                        Json(HealthResponse {
                            status: "ok".into(),
                            activity,
                        })
                    }),
                );
                ready.send(()).unwrap();
                axum::serve(listener, app).await.unwrap();
            });
        });
        listening.recv().unwrap();
    }

    #[test]
    fn the_state_follows_the_daemons_activity() {
        let dir = tempfile::tempdir().unwrap();
        let active = dir.path().join("active.sock");
        let idle = dir.path().join("idle.sock");
        daemon(&active, DaemonActivity::Active);
        daemon(&idle, DaemonActivity::Idle);

        assert_eq!(
            DaemonProbe::new(active).unwrap().state(),
            DaemonState::Active
        );
        assert_eq!(DaemonProbe::new(idle).unwrap().state(), DaemonState::Idle);
    }

    #[test]
    fn without_a_daemon_on_the_socket_it_is_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let probe = DaemonProbe::new(dir.path().join("nobody.sock")).unwrap();

        assert_eq!(probe.state(), DaemonState::Stopped);
    }
}
