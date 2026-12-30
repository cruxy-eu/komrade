//! What the menu bar item knows about the daemon, and how it finds out.

use std::convert::Infallible;
use std::path::PathBuf;
use std::time::Duration;

use backon::{ConstantBuilder, Retryable};
use komrade_control_api::StreamMessage;
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_fleet_client::{Activity, FleetClient, Health, PollingChange};
use komrade_questions_client::{OpenQuestions, QuestionsClient};
use tokio::sync::watch;

/// What the menu bar item shows about the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonState {
    /// The daemon runs, and started or was told to start lately.
    Active,
    /// The daemon runs, and that was a while ago or it was told to stop.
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
    /// Whether it asks GitHub anything. `true` when no daemon answers.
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
    /// Keep everything current from now on, with nothing open.
    Start,
    /// Rest until it is told to start or HQ or the picker is opened.
    Stop,
    EnableGithub,
    /// Ask GitHub nothing, also while HQ or the picker is open.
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

/// Follows the health of the daemon on a Unix socket and what agents ask me, and
/// tells the daemon what the menu was asked to.
///
/// Following them does not count as activity, so the probe never keeps the
/// daemon awake. A thread of its own follows it, so what the daemon said last
/// is there at once, and a daemon that stops is seen as its stream ends.
pub struct DaemonProbe {
    fleet: FleetClient,
    /// `None` until it is known whether a daemon answers.
    said: watch::Receiver<Option<DaemonStatus>>,
    /// `None` while no daemon says it.
    questions: watch::Receiver<Option<OpenQuestions>>,
    runtime: tokio::runtime::Runtime,
}

/// Why a stream is not followed any more, or never was.
struct NotFollowed;

impl DaemonProbe {
    /// How long the daemon gets to answer before it counts as stopped.
    const TIMEOUT: Duration = Duration::from_secs(1);

    /// How long after its stream ended the daemon is looked for again, and
    /// again after that, for as long as there is none.
    const LOOK_AGAIN: ConstantBuilder = ConstantBuilder::new()
        .with_delay(Duration::from_secs(1))
        .without_max_times();

    /// How long the daemon may say nothing before it counts as stopped: twice
    /// as long as it waits between two pings. One that hangs keeps its socket
    /// open.
    const SILENCE: Duration = Duration::from_secs(30);

    pub fn new(socket: PathBuf) -> Result<Self, ProbeError> {
        Self::with_silence(socket, Self::SILENCE)
    }

    fn with_silence(socket: PathBuf, silence: Duration) -> Result<Self, ProbeError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|error| ProbeError::Runtime {
                reason: error.to_string(),
            })?;
        let configuration = ControlClientConfiguration {
            request_timeout: Self::TIMEOUT,
            silence_limit: Some(silence),
            ..ControlClientConfiguration::new(socket)
        };
        let control = ControlClient::new(configuration).map_err(|error| ProbeError::Client {
            reason: error.to_string(),
        })?;
        let questions = Self::follow_questions(&runtime, QuestionsClient::new(control.clone()));
        let fleet = FleetClient::new(control);
        let (say, said) = watch::channel(None);
        let followed = fleet.clone();
        runtime.spawn(async move {
            let _: Result<Infallible, NotFollowed> = (|| Self::follow(&followed, &say))
                .retry(Self::LOOK_AGAIN)
                .notify(|_, _| {
                    say.send_replace(Some(DaemonStatus::STOPPED));
                })
                .await;
        });
        Ok(Self {
            fleet,
            said,
            questions,
            runtime,
        })
    }

    fn follow_questions(
        runtime: &tokio::runtime::Runtime,
        client: QuestionsClient,
    ) -> watch::Receiver<Option<OpenQuestions>> {
        let (say, questions) = watch::channel(None);
        runtime.spawn(async move {
            let _: Result<Infallible, NotFollowed> = (|| Self::hear_questions(&client, &say))
                .retry(Self::LOOK_AGAIN)
                .notify(|_, _| {
                    say.send_replace(None);
                })
                .await;
        });
        questions
    }

    /// Says the list each time that something of it changed, until its stream ends.
    async fn hear_questions(
        client: &QuestionsClient,
        say: &watch::Sender<Option<OpenQuestions>>,
    ) -> Result<Infallible, NotFollowed> {
        let mut stream = client.follow().await.map_err(|_| NotFollowed)?;
        let first = tokio::time::timeout(Self::TIMEOUT, stream.next()).await;
        let mut message = first.map_err(|_| NotFollowed)?;
        loop {
            match message.map_err(|_| NotFollowed)? {
                StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                    say.send_replace(Some(snapshot.state));
                }
                StreamMessage::Change(change) => say.send_modify(|list| {
                    if let Some(list) = list {
                        list.apply(change.change);
                    }
                }),
            }
            message = stream.next().await;
        }
    }

    /// What agents ask me now, and `None` when no daemon says it.
    pub fn questions(&self) -> watch::Ref<'_, Option<OpenQuestions>> {
        self.questions.borrow()
    }

    /// Says each health of the daemon, until its stream ends.
    async fn follow(
        fleet: &FleetClient,
        say: &watch::Sender<Option<DaemonStatus>>,
    ) -> Result<Infallible, NotFollowed> {
        let mut stream = fleet.follow_health().await.map_err(|_| NotFollowed)?;
        let first = tokio::time::timeout(Self::TIMEOUT, stream.next()).await;
        let mut message = first.map_err(|_| NotFollowed)?;
        loop {
            let health = match message.map_err(|_| NotFollowed)? {
                StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                    snapshot.state
                }
                StreamMessage::Change(change) => change.change,
            };
            say.send_replace(Some(DaemonStatus::from(health)));
            message = stream.next().await;
        }
    }

    /// What the daemon said last. Waits only for the first time that it is
    /// known, for at most [`Self::TIMEOUT`].
    pub fn status(&mut self) -> DaemonStatus {
        let known = async {
            let said = self.said.wait_for(Option::is_some);
            match tokio::time::timeout(Self::TIMEOUT, said).await {
                Ok(Ok(said)) => *said,
                Ok(Err(_)) | Err(_) => None,
            }
        };
        self.runtime
            .block_on(known)
            .unwrap_or(DaemonStatus::STOPPED)
    }

    /// Tell the daemon to do `command`, and return what it says after
    /// that. Blocks for at most [`Self::TIMEOUT`].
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
    use std::time::Instant;

    use komrade_control_api::{Actor, RunId, Token};
    use komrade_control_server::{
        ControlPlane, ControlServer, ControlServerConfiguration, NotProven, Proofs,
    };
    use komrade_fleet::{
        DaemonHealth, MemoryDaemonHealth, MemoryFleetStores, MemoryPairing, MemoryProjectDirs,
        MemoryProjectWorkspaces, ProjectDir,
    };
    use komrade_fleet_server::{FleetContext, FleetServer};
    use komrade_kernel::{MachineName, SessionAddress};
    use komrade_questions::{
        Asker, Askers, AskersError, InTerminal, MemoryQuestionStore, QuestionRef, QuestionsConfig,
        SeenInTerminals, StandsStillOn, StillAsks,
    };
    use komrade_questions_server::{NoMail, QuestionsServer};

    use super::*;

    #[derive(Default)]
    struct Fleet {
        stores: MemoryFleetStores,
        dirs: MemoryProjectDirs,
        pairing: MemoryPairing,
        health: MemoryDaemonHealth,
    }

    impl FleetContext for Fleet {
        type Stores = MemoryFleetStores;
        type Dirs = MemoryProjectDirs;
        type Pairing = MemoryPairing;
        type Health = MemoryDaemonHealth;

        fn stores(&self) -> &MemoryFleetStores {
            &self.stores
        }

        fn dirs(&self) -> &MemoryProjectDirs {
            &self.dirs
        }

        fn pairing(&self) -> &MemoryPairing {
            &self.pairing
        }

        fn health(&self) -> &MemoryDaemonHealth {
            &self.health
        }

        fn workspaces_root(&self) -> ProjectDir {
            ProjectDir::new("/srv/projects").unwrap()
        }

        fn this_machine(&self) -> MachineName {
            MachineName::new("laptop").unwrap()
        }

        fn me(&self) -> komrade_kernel::KomradeName {
            komrade_kernel::KomradeName::new("tom").unwrap()
        }
    }

    /// Sessions of which one waits for a permission.
    struct OneWaits;

    impl Askers for OneWaits {
        async fn still_asks(&self, _: &Asker) -> StillAsks {
            StillAsks::NotKnown
        }

        async fn refs(&self, _: Option<&SessionAddress>) -> Vec<QuestionRef> {
            Vec::new()
        }

        async fn in_terminals(&self) -> Result<SeenInTerminals, AskersError> {
            let waits = InTerminal {
                session: "a1b2c3d4".into(),
                address: None,
                helper: None,
                on: StandsStillOn::Permission,
                wants: None,
                since: std::time::SystemTime::UNIX_EPOCH.into(),
            };
            Ok(SeenInTerminals {
                all: vec![waits],
                ..SeenInTerminals::default()
            })
        }
    }

    /// No agent runs whoever asks.
    struct NoAgentAsks;

    impl Proofs for NoAgentAsks {
        async fn prove(&self, _: Token) -> Result<Actor, NotProven> {
            Err(NotProven::DoesNotHold {
                reason: "this daemon gives out no tokens".to_owned(),
            })
        }

        async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
            Ok(None)
        }
    }

    /// A daemon on a runtime of its own, as the probe blocks the thread it is
    /// asked on. It stops when this is dropped.
    struct Running {
        health: MemoryDaemonHealth,
        _server: ControlServer,
        runtime: tokio::runtime::Runtime,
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
        let workspaces = MemoryProjectWorkspaces::default();
        let (fleet, _events) = FleetServer::start(fleet, workspaces, RunId::from_random_bits(7));
        let started = runtime.block_on(QuestionsServer::start(
            OneWaits,
            NoMail,
            MemoryQuestionStore::new(),
            QuestionsConfig::default(),
            RunId::from_random_bits(7),
        ));
        let (questions, _events) = started.unwrap();
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.prove_with(NoAgentAsks);
        plane.mount(questions).unwrap();
        plane.mount_subject(fleet.health()).unwrap();
        plane.mount(fleet).unwrap();
        let listener = tokio::net::UnixListener::bind(socket).unwrap();
        let server = ControlServer::start(plane, listener);
        drop(entered);
        Running {
            health,
            _server: server,
            runtime,
        }
    }

    fn status(state: DaemonState, github_polling: bool) -> DaemonStatus {
        DaemonStatus {
            state,
            github_polling,
        }
    }

    /// Asks until what is said of the daemon is `expected`. A machine that has much to do may take long.
    fn until(expected: DaemonStatus, mut said: impl FnMut() -> DaemonStatus) {
        let started = Instant::now();
        loop {
            let status = said();
            if status == expected {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "the daemon is not {expected:?}: {status:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn once(probe: &mut DaemonProbe, expected: DaemonStatus) {
        until(expected, || probe.status());
    }

    #[test]
    fn the_state_follows_the_daemons_activity() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let daemon = daemon(&socket);
        let mut probe = DaemonProbe::new(socket).unwrap();
        once(&mut probe, status(DaemonState::Active, true));

        let stop = komrade_fleet::PollingChange::Stop;
        daemon.runtime.block_on(daemon.health.change_polling(stop));

        once(&mut probe, status(DaemonState::Idle, true));
    }

    #[test]
    fn who_waits_for_me_is_known_until_the_daemon_is_gone() {
        let waits =
            |probe: &DaemonProbe| probe.questions().as_ref().map(|it| it.in_terminals.len());
        let until = |expected, probe: &DaemonProbe| {
            let started = Instant::now();
            while waits(probe) != expected {
                let waited = started.elapsed();
                assert!(waited < Duration::from_secs(60), "{:?}", waits(probe));
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let daemon = daemon(&socket);
        let probe = DaemonProbe::new(socket).unwrap();
        until(Some(1), &probe);

        drop(daemon);

        until(None, &probe);
    }

    #[test]
    fn a_command_reaches_the_daemon_and_returns_what_it_says_after() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon(&socket);
        let mut probe = DaemonProbe::new(socket).unwrap();

        until(status(DaemonState::Active, false), || {
            probe.send(Command::DisableGithub)
        });
        until(status(DaemonState::Idle, false), || {
            probe.send(Command::Stop)
        });
        once(&mut probe, status(DaemonState::Idle, false));
        until(status(DaemonState::Active, false), || {
            probe.send(Command::Start)
        });
        until(status(DaemonState::Active, true), || {
            probe.send(Command::EnableGithub)
        });
    }

    #[test]
    fn a_daemon_that_is_gone_is_seen_and_so_is_the_next_one_on_a_new_socket_file() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let first = daemon(&socket);
        let mut probe = DaemonProbe::new(socket.clone()).unwrap();
        once(&mut probe, status(DaemonState::Active, true));

        drop(first);
        once(&mut probe, status(DaemonState::Stopped, true));

        std::fs::remove_file(&socket).unwrap();
        let _next = daemon(&socket);
        once(&mut probe, status(DaemonState::Active, true));
        until(status(DaemonState::Idle, true), || {
            probe.send(Command::Stop)
        });
    }

    /// The daemon of the test pings every 15 seconds, so it is silent for longer than the probe takes here.
    #[test]
    fn a_daemon_that_says_nothing_with_its_socket_open_is_stopped_and_is_looked_for_again() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon(&socket);
        let mut probe = DaemonProbe::with_silence(socket, Duration::from_millis(500)).unwrap();
        once(&mut probe, status(DaemonState::Active, true));

        once(&mut probe, status(DaemonState::Stopped, true));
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
