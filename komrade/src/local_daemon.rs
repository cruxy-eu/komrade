//! The daemon on this machine, as the commands that need it reach it.

pub mod asking;
#[cfg(test)]
pub mod fake;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Args;
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError, StreamError};
use komrade_daemon::ServiceKind;
use komrade_dirs::KomradeDirs;
use komrade_fleet_client::{Directory, FleetClient};
use komrade_journal_client::JournalClient;
use komrade_machine::prelude::*;
use komrade_questions_client::QuestionsClient;
use komrade_review_client::{Inbox, Review, ReviewClient};
use komrade_sessions_client::{SessionList, SessionsClient, Token};
use komrade_start_api::{StartWithSessionError, StartWorkspaceWithSession, StartedWithSession};
use komrade_walkie_talkie_client::{WAITS_WITHIN, WalkieTalkieClient};
use komrade_workspaces_client::{Tree, WorkspacesClient};

use crate::error::CmdError;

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

/// Where a daemon that runs as a service says why it ended.
pub fn where_its_log_is() -> String {
    if cfg!(target_os = "macos") {
        let log = KomradeDirs::from_env().map(|dirs| dirs.log("daemon"));
        let log = log.map_or_else(
            |_| "`daemon.log`".to_owned(),
            |it| format!("`{}`", it.display()),
        );
        return format!("its log says in {log}");
    }
    let unit = ServiceKind::Daemon.systemd_unit();
    format!("its log says with `journalctl --user -u {unit}`")
}

/// That no daemon listens on `socket`, in words.
fn no_daemon(socket: &Path) -> CmdError {
    CmdError::failed(format!(
        "No komrade daemon running (nothing listening on {}). `komrade daemon install` runs one as a service. If there \
         is a service already, {} why it ended.",
        socket.display(),
        where_its_log_is()
    ))
}

/// That the daemon on `socket` was asked to do something and gave no answer, in words.
fn unanswered(socket: &Path) -> CmdError {
    CmdError::failed(format!(
        "The daemon on {} gave no answer in time, or stopped before it did. What you asked may have been done, or may \
         still be: look before you ask again.",
        socket.display()
    ))
}

/// That the daemon on `socket` does not say how things stand, in words. Nothing was asked of it.
fn silent(socket: &Path) -> CmdError {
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

/// How long one try to send or to read mail may take. A command makes three, and an agent waits half a minute at most.
const MAIL_TIMEOUT: Duration = Duration::from_secs(9);

/// How long a request that waits for mail may take: as long as the daemon holds it, and the time to answer.
const MAIL_WAIT_TIMEOUT: Duration = WAITS_WITHIN.saturating_add(Duration::from_secs(10));

/// How long an open stream may bring nothing, not even the ping that a daemon sends every fifteen seconds, before the
/// daemon counts as one that hangs.
const SILENCE_LIMIT: Duration = Duration::from_secs(45);

/// The control plane of the daemon on this machine. A clone shares its connections.
#[derive(Clone)]
pub struct ControlPlane {
    control: ControlClient,
    /// Waits as long as an operation on worktrees takes.
    patient: ControlClient,
    /// Gives up early, because what it asks can be asked again.
    impatient: ControlClient,
    /// Gives the daemon the time that it holds a request that waits for mail.
    waiting: ControlClient,
    socket: PathBuf,
}

impl ControlPlane {
    /// That of the daemon listening on the socket of `args`, or on the default socket, asked by me.
    pub fn at(args: SocketArgs) -> Result<Self, CmdError> {
        Self::asked_by(args, None)
    }

    /// The same, asked by the session whose `token` this is.
    pub fn showing(args: SocketArgs, token: Token) -> Result<Self, CmdError> {
        Self::asked_by(args, Some(token))
    }

    fn asked_by(args: SocketArgs, token: Option<Token>) -> Result<Self, CmdError> {
        let socket = daemon_socket(args.socket)?;
        let configuration = ControlClientConfiguration {
            silence_limit: Some(SILENCE_LIMIT),
            token,
            ..ControlClientConfiguration::new(socket.clone())
        };
        let failed = || CmdError::failed("Failed to create the client of the daemon");
        let patient = ControlClient::new(ControlClientConfiguration {
            request_timeout: WORKTREES_TIMEOUT,
            ..configuration.clone()
        })
        .or_raise(failed)?;
        let impatient = ControlClient::new(ControlClientConfiguration {
            request_timeout: MAIL_TIMEOUT,
            ..configuration.clone()
        })
        .or_raise(failed)?;
        let waiting = ControlClient::new(ControlClientConfiguration {
            request_timeout: MAIL_WAIT_TIMEOUT,
            ..configuration.clone()
        })
        .or_raise(failed)?;
        let control = ControlClient::new(configuration).or_raise(failed)?;
        Ok(Self {
            control,
            patient,
            impatient,
            waiting,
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

    pub fn journal(&self) -> JournalClient {
        JournalClient::new(self.control.clone())
    }

    pub fn questions(&self) -> QuestionsClient {
        QuestionsClient::new(self.control.clone())
    }

    pub fn walkie_talkie(&self) -> WalkieTalkieClient {
        WalkieTalkieClient::new(self.impatient.clone())
    }

    /// The mail, for whoever waits for some.
    pub fn walkie_talkie_that_waits(&self) -> WalkieTalkieClient {
        WalkieTalkieClient::new(self.waiting.clone())
    }

    /// Where the daemon listens.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    pub fn workspaces(&self) -> WorkspacesClient {
        WorkspacesClient::new(self.control.clone())
    }

    /// The workspaces, for an operation on worktrees.
    pub fn patient_workspaces(&self) -> WorkspacesClient {
        WorkspacesClient::new(self.patient.clone())
    }

    /// Has the daemon make a workspace and start a session in it, which takes as long as an operation on worktrees.
    pub async fn start_workspace_with_session(
        &self,
        start: StartWorkspaceWithSession,
    ) -> Result<std::result::Result<StartedWithSession, StartWithSessionError>, SendError> {
        self.patient.send(start).await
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

    /// The inbox, as it is now. Review asks the forges when somebody begins to follow it, and what they say comes later.
    pub async fn inbox(&self) -> Result<Inbox, CmdError> {
        let inbox = self.control.snapshot::<Review>().await;
        inbox.map_err(|error| self.unread(&error).into())
    }

    /// What the daemon answered to an operation, or why there is none: in its own words when it gave any.
    pub fn answered<T, E: std::error::Error>(
        &self,
        sent: std::result::Result<std::result::Result<T, E>, SendError>,
    ) -> Result<T, CmdError> {
        match sent {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(refused)) => bail!(CmdError::failed(refused.to_string())),
            Err(unsent) => bail!(self.unsent(&unsent)),
        }
    }

    /// Why the daemon gave no answer of its own, in words.
    pub fn unsent(&self, error: &SendError) -> CmdError {
        match error {
            SendError::Unreachable => nothing_listens(&self.socket),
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
            StreamError::Unreachable => nothing_listens(&self.socket),
            StreamError::Unanswered => silent(&self.socket),
            StreamError::NotServed { .. } => older_daemon(),
            StreamError::Unreadable => other_daemon(),
            error => CmdError::failed(error.to_string()),
        }
    }
}

fn older_daemon() -> CmdError {
    CmdError::failed(
        "The daemon is older than this command and does not serve it. After an update, `komrade daemon install` starts \
         the new one, with the options that you gave it before.",
    )
}

/// The live state of a daemon from before it had one is empty, which reads as none.
fn other_daemon() -> CmdError {
    CmdError::failed(
        "The daemon is older than this command, or of another version, and they do not read each other. After \
         an update, `komrade daemon install` starts the new one, with the options that you gave it before.",
    )
}

fn not_running(feature: &str) -> CmdError {
    CmdError::failed(format!(
        "The daemon runs, but not its {feature}. Its log says why."
    ))
}

/// That no daemon listens on `socket`, and why that may be the wrong one to ask.
fn nothing_listens(socket: &Path) -> CmdError {
    let none = no_daemon(socket);
    let default = KomradeDirs::from_env().map(|dirs| dirs.socket("daemon"));
    let which = match default {
        Ok(default) if default == socket => WhichSocket::Default,
        Ok(_) | Err(_) => WhichSocket::Named,
    };
    match socket_without_a_login(which, std::env::var_os("XDG_RUNTIME_DIR").as_deref()) {
        Some(why) => CmdError::failed(format!("{none} {why}")),
        None => none,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WhichSocket {
    Default,
    Named,
}

/// What to know of the default socket where nobody logged in, as after `su` or in cron: a daemon that runs as a service of
/// systemd listens on another one.
fn socket_without_a_login(socket: WhichSocket, runtime: Option<&OsStr>) -> Option<&'static str> {
    (cfg!(target_os = "linux") && socket == WhichSocket::Default && runtime.is_none()).then_some(
        "`XDG_RUNTIME_DIR` is not set here, as after `su` or in cron, and a daemon that runs as a service listens below \
         it: set it to `/run/user/` with the number of your user, which `id -u` says.",
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{self, Write};
    use std::sync::{Arc, Mutex};

    use komrade_control_api::{Actor, AnyOperation, Feature, Revision, RunId, Snapshot};
    use komrade_control_server::{
        ControlPlane as Served, ControlServer, ControlServerConfiguration, FeatureServer,
        MayFollow, Publisher, Reply, SnapshotError,
    };
    use serde::{Deserialize, Serialize};
    use tokio::net::UnixListener;
    use tokio::sync::Notify;

    use super::*;

    /// What was printed, for a test that waits for more of it.
    #[derive(Clone, Default)]
    pub(crate) struct Paper {
        text: Arc<Mutex<Vec<u8>>>,
        written: Arc<Notify>,
    }

    impl Write for Paper {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.text.lock().unwrap().extend(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.written.notify_one();
            Ok(())
        }
    }

    impl Paper {
        pub(crate) fn text(&self) -> String {
            String::from_utf8(self.text.lock().unwrap().clone()).unwrap()
        }

        pub(crate) async fn until(&self, there: &str) -> String {
            while !self.text().contains(there) {
                self.written.notified().await;
            }
            self.text()
        }
    }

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

        async fn carry_out(&self, _: Actor, operation: OperationOfBefore) -> Reply {
            self.asked.lock().unwrap().push(format!("{operation:?}"));
            panic!("an older daemon was asked {operation:?}")
        }

        fn may_follow(&self, _: &Actor) -> MayFollow {
            MayFollow::Yes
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
    #[cfg(target_os = "linux")]
    fn that_the_socket_may_be_another_one_is_said_only_without_a_runtime_directory() {
        let login = Some(OsStr::new("/run/user/1000"));

        let without = socket_without_a_login(WhichSocket::Default, None).unwrap();

        assert!(without.contains("`XDG_RUNTIME_DIR`"), "{without}");
        assert_eq!(socket_without_a_login(WhichSocket::Default, login), None);
        assert_eq!(
            socket_without_a_login(WhichSocket::Named, None),
            None,
            "I named it"
        );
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
            without.starts_with("The daemon runs, but not its workspaces."),
            "{without}"
        );
        assert!(none.starts_with("No komrade daemon running"), "{none}");
        let logs = ["journalctl --user -u komrade", "daemon.log"];
        assert!(logs.iter().any(|log| none.contains(log)), "{none}");
        for to_do in [&none, &older] {
            assert!(to_do.contains("`komrade daemon install`"), "{to_do}");
        }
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
