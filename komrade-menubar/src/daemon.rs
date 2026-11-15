//! What the menu bar item knows about the daemon, and how it finds out.

use std::path::PathBuf;
use std::time::Duration;

use komrade_api_client::{ApiClient, DaemonActivity, HealthResponse, PollingRequest};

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

/// What the daemon says about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DaemonStatus {
    pub state: DaemonState,
    /// Whether it asks GitHub for pull requests on its own. `true` when no
    /// daemon answers.
    pub github_polling: bool,
}

impl DaemonStatus {
    const STOPPED: Self = Self {
        state: DaemonState::Stopped,
        github_polling: true,
    };

    pub fn description(self) -> String {
        match (self.state, self.github_polling) {
            (DaemonState::Stopped, _) | (_, true) => self.state.description().to_string(),
            (_, false) => format!("{}, not polling GitHub", self.state.description()),
        }
    }

    /// Whether the menu offers `command` now.
    pub fn offers(self, command: Command) -> bool {
        match (command, self.state) {
            (_, DaemonState::Stopped) => false,
            (Command::Start, state) => state == DaemonState::Idle,
            (Command::Stop, state) => state == DaemonState::Active,
            (Command::EnableGithub, _) => !self.github_polling,
            (Command::DisableGithub, _) => self.github_polling,
        }
    }
}

impl From<HealthResponse> for DaemonStatus {
    fn from(health: HealthResponse) -> Self {
        Self {
            state: DaemonState::from(health.activity),
            github_polling: health.github_polling,
        }
    }
}

/// What the menu can tell the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Refresh the overview from now on, as a read of it would.
    Start,
    /// Refresh nothing until the overview is read again.
    Stop,
    /// Ask GitHub for pull requests every so often.
    EnableGithub,
    /// Ask GitHub only when someone starts reading the overview.
    DisableGithub,
}

impl Command {
    pub const ALL: [Self; 4] = [
        Self::Start,
        Self::Stop,
        Self::EnableGithub,
        Self::DisableGithub,
    ];

    /// What the menu calls it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Start => "Start polling",
            Self::Stop => "Stop polling",
            Self::EnableGithub => "Enable polling GitHub",
            Self::DisableGithub => "Disable polling GitHub",
        }
    }

    fn request(self) -> PollingRequest {
        match self {
            Self::Start => PollingRequest {
                running: Some(true),
                github: None,
            },
            Self::Stop => PollingRequest {
                running: Some(false),
                github: None,
            },
            Self::EnableGithub => PollingRequest {
                running: None,
                github: Some(true),
            },
            Self::DisableGithub => PollingRequest {
                running: None,
                github: Some(false),
            },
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

/// Asks the daemon on a Unix socket for its state, and tells it what the
/// menu was asked to.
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

    /// What the daemon says now. Blocks for at most [`Self::TIMEOUT`].
    pub fn status(&self) -> DaemonStatus {
        let health = self.runtime.block_on(async {
            tokio::time::timeout(Self::TIMEOUT, self.client.health().check()).await
        });
        match health {
            Ok(Ok(health)) => DaemonStatus::from(health),
            Ok(Err(_)) | Err(_) => DaemonStatus::STOPPED,
        }
    }

    /// Tell the daemon to do `command`, and return what it says after
    /// that. Blocks for at most [`Self::TIMEOUT`].
    pub fn send(&self, command: Command) -> DaemonStatus {
        let request = command.request();
        let health = self.runtime.block_on(async {
            tokio::time::timeout(Self::TIMEOUT, self.client.health().set_polling(&request)).await
        });
        match health {
            Ok(Ok(health)) => DaemonStatus::from(health),
            // A daemon that does not know the command is still there.
            Ok(Err(_)) | Err(_) => self.status(),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use axum::{Json, Router, routing::get, routing::post};
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    /// Serve a health endpoint reporting `activity` on `socket`, from a
    /// thread of its own: the probe blocks the thread it is asked on.
    /// Returns the polling requests it gets; after one, it says it does not
    /// poll GitHub.
    fn daemon(socket: &Path, activity: DaemonActivity) -> Arc<Mutex<Vec<PollingRequest>>> {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let received = Arc::clone(&requests);
        let socket = socket.to_path_buf();
        let (ready, listening) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                let listener = tokio::net::UnixListener::bind(&socket).unwrap();
                let app = Router::new()
                    .route(
                        "/api/health",
                        get(move || async move {
                            Json(HealthResponse {
                                status: "ok".into(),
                                activity,
                                github_polling: true,
                            })
                        }),
                    )
                    .route(
                        "/api/polling",
                        post(move |Json(request): Json<PollingRequest>| async move {
                            received.lock().unwrap().push(request);
                            Json(HealthResponse {
                                status: "ok".into(),
                                activity,
                                github_polling: false,
                            })
                        }),
                    );
                ready.send(()).unwrap();
                axum::serve(listener, app).await.unwrap();
            });
        });
        listening.recv().unwrap();
        requests
    }

    fn status(state: DaemonState, github_polling: bool) -> DaemonStatus {
        DaemonStatus {
            state,
            github_polling,
        }
    }

    #[test]
    fn the_state_follows_the_daemons_activity() {
        let dir = tempfile::tempdir().unwrap();
        let active = dir.path().join("active.sock");
        let idle = dir.path().join("idle.sock");
        daemon(&active, DaemonActivity::Active);
        daemon(&idle, DaemonActivity::Idle);

        assert_eq!(
            DaemonProbe::new(active).unwrap().status(),
            status(DaemonState::Active, true)
        );
        assert_eq!(
            DaemonProbe::new(idle).unwrap().status(),
            status(DaemonState::Idle, true)
        );
    }

    #[test]
    fn a_command_reaches_the_daemon_and_returns_what_it_says_after() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let requests = daemon(&socket, DaemonActivity::Active);
        let probe = DaemonProbe::new(socket).unwrap();

        let after = probe.send(Command::DisableGithub);
        probe.send(Command::Stop);

        assert_eq!(after, status(DaemonState::Active, false));
        assert_eq!(
            *requests.lock().unwrap(),
            vec![
                PollingRequest {
                    running: None,
                    github: Some(false),
                },
                PollingRequest {
                    running: Some(false),
                    github: None,
                },
            ]
        );
    }

    #[test]
    fn the_menu_offers_what_would_change_something() {
        let offered = |status: DaemonStatus| -> Vec<Command> {
            Command::ALL
                .into_iter()
                .filter(|command| status.offers(*command))
                .collect()
        };

        assert_eq!(
            offered(status(DaemonState::Active, true)),
            vec![Command::Stop, Command::DisableGithub]
        );
        assert_eq!(
            offered(status(DaemonState::Idle, false)),
            vec![Command::Start, Command::EnableGithub]
        );
        assert_eq!(offered(status(DaemonState::Stopped, true)), Vec::new());
        assert_eq!(
            status(DaemonState::Idle, false).description(),
            "komrade daemon is idle, not polling GitHub"
        );
    }

    #[test]
    fn without_a_daemon_on_the_socket_it_is_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let probe = DaemonProbe::new(dir.path().join("nobody.sock")).unwrap();

        assert_eq!(probe.status(), status(DaemonState::Stopped, true));
        assert_eq!(
            probe.send(Command::Start),
            status(DaemonState::Stopped, true)
        );
    }
}
