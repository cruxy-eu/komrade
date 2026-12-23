//! What the menu bar item knows about the daemon, and how it finds out.

use std::path::PathBuf;
use std::time::Duration;

use komrade_control_api::StreamMessage;
use komrade_control_client::{ControlClient, ControlClientConfiguration, SubjectStream};
use komrade_fleet_client::{Activity, Daemon, FleetClient, Health, PollingChange};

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

impl From<Activity> for DaemonState {
    fn from(activity: Activity) -> Self {
        match activity {
            Activity::Active => Self::Active,
            Activity::Idle => Self::Idle,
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

impl From<Health> for DaemonStatus {
    fn from(health: Health) -> Self {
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

    fn change(self) -> PollingChange {
        match self {
            Self::Start => PollingChange::Start,
            Self::Stop => PollingChange::Stop,
            Self::EnableGithub => PollingChange::EnableGithub,
            Self::DisableGithub => PollingChange::DisableGithub,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("failed to start the runtime: {reason}")]
    Runtime { reason: String },
    #[error("failed to build the daemon client: {reason}")]
    Client { reason: String },
}

/// Follows the health of the daemon on a Unix socket, and tells it what the
/// menu was asked to.
///
/// Following it does not count as activity, so the probe never keeps the
/// daemon awake. The stream stays open between two looks; one that ended is
/// opened again at the next look, so a daemon that starts later is found.
pub struct DaemonProbe {
    fleet: FleetClient,
    followed: Option<Followed>,
    runtime: tokio::runtime::Runtime,
}

/// The open stream of the health, and what it said last.
struct Followed {
    stream: SubjectStream<Daemon>,
    health: Health,
}

impl Followed {
    /// How long a look waits for what the daemon may have sent.
    const LOOK: Duration = Duration::from_millis(20);

    /// Opens the stream. `None` when no daemon says how it is doing.
    async fn open(fleet: &FleetClient) -> Option<Self> {
        let mut stream = fleet.follow_health().await.ok()?;
        let health = Self::said(&mut stream).await?;
        Some(Self { stream, health })
    }

    /// The next health that the daemon says. `None` once the stream ended.
    async fn said(stream: &mut SubjectStream<Daemon>) -> Option<Health> {
        match stream.next().await.ok()? {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                Some(snapshot.state)
            }
            StreamMessage::Change(change) => Some(change.change),
        }
    }

    /// Takes in all that the daemon said since. `None` once the stream ended.
    async fn catch_up(mut self) -> Option<Self> {
        while let Ok(said) = tokio::time::timeout(Self::LOOK, Self::said(&mut self.stream)).await {
            self.health = said?;
        }
        Some(self)
    }
}

impl DaemonProbe {
    /// How long the daemon gets to answer before it counts as stopped.
    const TIMEOUT: Duration = Duration::from_secs(1);

    pub fn new(socket: PathBuf) -> Result<Self, ProbeError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| ProbeError::Runtime {
                reason: error.to_string(),
            })?;
        let configuration = ControlClientConfiguration {
            request_timeout: Self::TIMEOUT,
            ..ControlClientConfiguration::new(socket)
        };
        let control = ControlClient::new(configuration).map_err(|error| ProbeError::Client {
            reason: error.to_string(),
        })?;
        Ok(Self {
            fleet: FleetClient::new(control),
            followed: None,
            runtime,
        })
    }

    /// What the daemon says now. Blocks for about [`Self::TIMEOUT`] at most.
    pub fn status(&mut self) -> DaemonStatus {
        let followed = self.followed.take();
        let fleet = &self.fleet;
        let looking = async {
            let still_open = match followed {
                Some(followed) => followed.catch_up().await,
                None => None,
            };
            match still_open {
                Some(followed) => Some(followed),
                None => Followed::open(fleet).await,
            }
        };
        self.followed = self
            .runtime
            .block_on(async { tokio::time::timeout(Self::TIMEOUT, looking).await })
            .unwrap_or_default();
        match &self.followed {
            Some(followed) => DaemonStatus::from(followed.health),
            None => DaemonStatus::STOPPED,
        }
    }

    /// Tell the daemon to do `command`, and return what it says after
    /// that. Blocks for about twice [`Self::TIMEOUT`] at most.
    pub fn send(&mut self, command: Command) -> DaemonStatus {
        let changed = self
            .runtime
            .block_on(self.fleet.change_polling(command.change()));
        match changed {
            Ok(Ok(health)) => DaemonStatus::from(health),
            Ok(Err(refused)) => match refused {},
            // A daemon that does not know the command is still there.
            Err(_) => self.status(),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;

    use komrade_control_api::RunId;
    use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
    use komrade_fleet::{
        DaemonHealth, FactoryDir, MemoryDaemonHealth, MemoryFactoryDirs, MemoryFactoryWorkspaces,
        MemoryFleetStores, MemoryPairing,
    };
    use komrade_fleet_server::{FleetContext, FleetServer};
    use komrade_kernel::MachineName;

    use super::*;

    #[derive(Default)]
    struct Fleet {
        stores: MemoryFleetStores,
        dirs: MemoryFactoryDirs,
        pairing: MemoryPairing,
        health: MemoryDaemonHealth,
    }

    impl FleetContext for Fleet {
        type Stores = MemoryFleetStores;
        type Dirs = MemoryFactoryDirs;
        type Pairing = MemoryPairing;
        type Health = MemoryDaemonHealth;

        fn stores(&self) -> &MemoryFleetStores {
            &self.stores
        }

        fn dirs(&self) -> &MemoryFactoryDirs {
            &self.dirs
        }

        fn pairing(&self) -> &MemoryPairing {
            &self.pairing
        }

        fn health(&self) -> &MemoryDaemonHealth {
            &self.health
        }

        fn workspaces_root(&self) -> FactoryDir {
            FactoryDir::new("/srv/factories").unwrap()
        }

        fn this_machine(&self) -> MachineName {
            MachineName::new("laptop").unwrap()
        }
    }

    /// A daemon on a runtime of its own, as the probe blocks the thread it is
    /// asked on. It stops when this is dropped.
    struct Running {
        health: MemoryDaemonHealth,
        _server: ControlServer,
        _runtime: tokio::runtime::Runtime,
    }

    fn daemon(socket: &Path) -> Running {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let entered = runtime.enter();
        let fleet = Fleet::default();
        let health = fleet.health.clone();
        let workspaces = MemoryFactoryWorkspaces::default();
        let (fleet, _events) = FleetServer::start(fleet, workspaces, RunId::from_random_bits(7));
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount_subject(fleet.health()).unwrap();
        plane.mount(fleet).unwrap();
        let listener = tokio::net::UnixListener::bind(socket).unwrap();
        let server = ControlServer::start(plane, listener);
        drop(entered);
        Running {
            health,
            _server: server,
            _runtime: runtime,
        }
    }

    fn status(state: DaemonState, github_polling: bool) -> DaemonStatus {
        DaemonStatus {
            state,
            github_polling,
        }
    }

    /// Looks until the daemon is said to be `expected`.
    fn once(probe: &mut DaemonProbe, expected: DaemonStatus) {
        let mut said = None;
        for _ in 0..200 {
            said = Some(probe.status());
            if said == Some(expected) {
                return;
            }
        }
        panic!("the daemon is not {expected:?}: {said:?}");
    }

    #[test]
    fn the_state_follows_the_daemons_activity() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let daemon = daemon(&socket);
        let mut probe = DaemonProbe::new(socket).unwrap();
        assert_eq!(probe.status(), status(DaemonState::Active, true));

        daemon
            .health
            .change_polling(komrade_fleet::PollingChange::Stop);

        once(&mut probe, status(DaemonState::Idle, true));
    }

    #[test]
    fn a_command_reaches_the_daemon_and_returns_what_it_says_after() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon(&socket);
        let mut probe = DaemonProbe::new(socket).unwrap();

        assert_eq!(
            probe.send(Command::DisableGithub),
            status(DaemonState::Active, false)
        );
        assert_eq!(probe.send(Command::Stop), status(DaemonState::Idle, false));
        assert_eq!(probe.status(), status(DaemonState::Idle, false));
        assert_eq!(
            probe.send(Command::Start),
            status(DaemonState::Active, false)
        );
        assert_eq!(
            probe.send(Command::EnableGithub),
            status(DaemonState::Active, true)
        );
    }

    #[test]
    fn a_daemon_that_stops_is_seen_and_so_is_the_next_one() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let first = daemon(&socket);
        let mut probe = DaemonProbe::new(socket.clone()).unwrap();
        assert_eq!(probe.status(), status(DaemonState::Active, true));

        drop(first);
        once(&mut probe, status(DaemonState::Stopped, true));

        std::fs::remove_file(&socket).unwrap();
        let _next = daemon(&socket);
        once(&mut probe, status(DaemonState::Active, true));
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
        let mut probe = DaemonProbe::new(dir.path().join("nobody.sock")).unwrap();

        assert_eq!(probe.status(), status(DaemonState::Stopped, true));
        assert_eq!(
            probe.send(Command::Start),
            status(DaemonState::Stopped, true)
        );
    }
}
