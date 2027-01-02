mod came_up;
mod fleet;
mod mail;
mod review;
mod workspaces;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use clap::Args;
use komrade_archive_sqlite::{FormerFiles, OpenArchiveError};
use komrade_daemon::{
    AgentDirs, ClientIn, Control, CoreServer, Lingering, ListenError, MeshPairing, MeshPlace,
    RepoCodesFile, ServeOpts, Service, ServiceKind, read_former_polling,
};
use komrade_dirs::{KomradeDirs, RepoDir};
use komrade_events::MemoryBus;
use komrade_fleet::{FleetStores, PollingChoice};
use komrade_machine::agent_files::AgentFiles;
use komrade_machine::config::FormerProjects;
use komrade_machine::dialog_files::DialogFiles;
use komrade_machine::prelude::*;
use komrade_machine::{Client, ConfigResolver};
use komrade_net::{Identity, Machines, Mesh, MeshOpts};
use komrade_questions::QuestionsConfig;
use komrade_session::{Session, SessionStores, SessionsEvent};
use komrade_session_files::{LeftSessions, read_left_in};
use komrade_store_sqlite::{SqliteStore, StoreError};
use komrade_workspaces_git::GitCheckouts;
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::cmd::daemon::came_up::CameUp;
use crate::cmd::daemon::fleet::{FALLBACK_MACHINE, FleetParts};
use crate::cmd::daemon::mail::MailParts;
use crate::cmd::daemon::workspaces::WorkspacesParts;
use crate::cmd::journal::journal_config;
use crate::error::CmdError;
use crate::global::{GlobalArgs, current_repo};
use crate::runtime::{Archive, Machine, SessionRecords};
use crate::service::UserServices;
use crate::shell::quoted;
use crate::stop_end::StopEnd;

/// Arguments for the daemon command.
#[derive(Args)]
pub struct DaemonArgs {
    /// Address for the HTTP API. The API has
    /// no authentication, so keep it on loopback unless other hosts must reach
    /// it. Machines are managed over the socket only.
    #[arg(long, env = "KOMRADE_LISTEN", default_value = "127.0.0.1:5667")]
    pub listen: SocketAddr,

    /// Unix socket the CLI talks to [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,

    /// Also run the orchestrator, which works the board's issues in sessions
    /// on this machine. Off by default.
    #[arg(long, env = "KOMRADE_ORCHESTRATOR")]
    pub orchestrator: bool,
}

impl DaemonArgs {
    /// The command line that runs the daemon with these arguments.
    fn to_args(&self) -> std::io::Result<Vec<String>> {
        let mut args = vec![
            "daemon".to_string(),
            "--listen".to_string(),
            self.listen.to_string(),
        ];
        if let Some(socket) = &self.socket {
            args.push("--socket".to_string());
            // The service runs somewhere else than I am.
            let socket = std::path::absolute(socket)?;
            args.push(socket.to_string_lossy().into_owned());
        }
        if self.orchestrator {
            args.push("--orchestrator".to_string());
        }
        Ok(args)
    }

    /// The service running this binary as the daemon with these arguments.
    fn service(&self, dirs: &KomradeDirs) -> Result<Service, CmdError> {
        let program = std::env::current_exe()
            .or_raise(|| CmdError::failed("Failed to locate the komrade binary"))?;
        let args = self
            .to_args()
            .or_raise(|| CmdError::failed("The path of the socket is not known"))?;
        Ok(Service {
            kind: ServiceKind::Daemon,
            program,
            args,
            env: UserServices::env(),
            log: dirs.log("daemon"),
        })
    }
}

/// Install the daemon as a service that starts at login, and start it.
pub fn daemon_install(args: DaemonArgs) -> Result<(), CmdError> {
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let service = args.service(&dirs)?;
    let manager = UserServices::manager()?;
    // Installing waits for an earlier service to go away.
    let definition = tokio::task::block_in_place(|| manager.install(&service))
        .or_raise(|| CmdError::failed("Failed to install the daemon service"))?;
    println!("Installed the komrade daemon service.");
    println!("  definition: {}", definition.display());
    println!(
        "  runs:       {} {}",
        service.program.display(),
        service.args.join(" ")
    );
    if cfg!(target_os = "macos") {
        println!("  log:        {}", service.log.display());
    }
    if let Some(ends) = ends_with_my_login(manager.lingering()) {
        println!("\n{ends}");
    }
    let socket = args.socket.unwrap_or_else(|| dirs.socket("daemon"));
    let service_runs = || manager.process(ServiceKind::Daemon);
    let came_up = CameUp::on(&socket, service_runs);
    let came_up = tokio::task::block_in_place(|| Handle::current().block_on(came_up));
    println!("\n{}", came_up.said(&socket)?);
    Ok(())
}

/// Why the daemon does not start, with the option that has it listen elsewhere.
fn cannot_listen(error: &ListenError) -> CmdError {
    let option = match error {
        ListenError::Address { .. } => "`--listen` names another address",
        ListenError::Socket { .. } => "`--socket` names another socket",
    };
    CmdError::failed(format!("The daemon cannot start: {error}. {option}"))
}

/// What to know of a service that ends with the login of its user, and none when it goes on, or when that is not known.
fn ends_with_my_login(lingering: Lingering) -> Option<&'static str> {
    match lingering {
        Lingering::Off => Some(
            "Lingering is off for your user. So systemd ends the daemon after your last logout, together with the \
             terminals that it opened,\nand starts it again only when you log in.\n\
             To have them go on without you, switch it on: loginctl enable-linger",
        ),
        Lingering::On | Lingering::NotKnown => None,
    }
}

/// Stop the daemon service and remove it.
pub fn daemon_uninstall() -> Result<(), CmdError> {
    let removed = UserServices::manager()?
        .uninstall(ServiceKind::Daemon)
        .or_raise(|| CmdError::failed("Failed to uninstall the daemon service"))?;
    match removed {
        Some(definition) => println!(
            "Stopped the komrade daemon service and removed {}.",
            definition.display()
        ),
        None => println!("No komrade daemon service is installed."),
    }
    Ok(())
}

/// Join the mesh and take this daemon's `place` in it: its own key
/// and the machines it trusts, reachable through the relay at `relay_url`.
///
/// A relay that does not answer does not keep it from joining; the mesh
/// keeps trying it. When it cannot join, `place` says why and the
/// daemon serves everything but its machines.
async fn join_mesh(dirs: KomradeDirs, relay_url: String, place: MeshPlace) {
    let joining = async {
        let identity = Identity::load_or_create(&dirs.secret_key())?;
        Mesh::bind(MeshOpts {
            identity,
            machines: Machines::new(dirs.machines()),
            name: hostname(),
            relay_url: Some(relay_url.clone()),
        })
        .await
    };
    match joining.await {
        Ok(mesh) => {
            tracing::info!(id = %mesh.id(), relay = relay_url, "joined the mesh");
            place.joined(mesh);
        }
        Err(error) => {
            tracing::warn!(?error, "running without the mesh: could not join it");
            place.not_joined(error.to_string());
        }
    }
}

/// What this machine calls itself to the ones it pairs with: its host name
/// without the domain.
fn hostname() -> String {
    let name = gethostname::gethostname();
    match name.to_string_lossy().split('.').next() {
        Some(short) if !short.is_empty() => short.to_string(),
        _ => FALLBACK_MACHINE.to_string(),
    }
}

/// The login name of the user whose daemon this is, as every login and service manager says it.
fn login() -> Option<String> {
    ["USER", "LOGNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|login| !login.is_empty()))
}

/// Runs the daemon until it is told to stop, which `end` hears.
pub async fn daemon(args: DaemonArgs, end: &StopEnd) -> Result<(), CmdError> {
    komrade_daemon::raise_open_files();
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let config = ConfigResolver::load(None, &dirs, &current_repo())
        .or_raise(|| CmdError::failed("Failed to load config"))?;
    match config.projects {
        FormerProjects::Gone => {}
        FormerProjects::StillThere => tracing::warn!(
            config = %dirs.config_file().display(),
            "`[projects]` in the config is not read any more: declare each project with \
             `komrade project add <name> --dir <path>`, and take `[projects]` out"
        ),
    }
    let daemon_config = config.daemon.clone();
    let branch_config = config.branch.clone();
    let journal = journal_config(&dirs.config_file())?;
    let store = open_store(&dirs.database()).await?;
    // Without a relay the daemon is local: it has no key, joins no mesh
    // and does not look at the machines it would trust.
    let relay_url = daemon_config.relay_url.clone();
    if let Some(relay_url) = &relay_url {
        if !Mesh::is_relay_url(relay_url) {
            bail!(CmdError::failed(format!(
                "`relay_url` in [daemon] is not a URL: {relay_url}"
            )));
        }
        Machines::new(dirs.machines())
            .list()
            .or_raise(|| CmdError::failed("The machines this daemon trusts cannot be read"))?;
    }
    let mesh = match relay_url {
        Some(_) => MeshPlace::joining(),
        None => MeshPlace::local(),
    };
    let socket = args.socket.unwrap_or_else(|| dirs.socket("daemon"));
    let this_komrade = this_komrade(&socket)?;
    let opts = ServeOpts {
        listen: args.listen,
        socket,
    };
    // Bound before the archive is opened: once the socket is this daemon's, no other daemon has the
    // archive open, nor the database it is moved from.
    let listeners = komrade_daemon::Listeners::bind(&opts)
        .await
        .map_err(|error| cannot_listen(&error))?;
    // An archive that cannot be opened is an error: the daemon does not run with nowhere to keep what it must not
    // lose.
    let archive = open_archive(
        &dirs.archive_database(),
        &dirs.former_workspace_database(),
        &dirs.archive_backups(),
        &LeftFiles {
            sessions: dirs.sessions(),
            polling: dirs.former_polling(),
        },
    )
    .await?;
    let (told, session_events) = mpsc::unbounded_channel();
    let machine = Machine::new(config, archive.sessions().clone(), told.clone(), None);
    let client = Client::new(machine);
    // The repository's agents override the user's.
    let mut agent_dirs = vec![dirs.agents()];
    if let Ok(root) = client
        .git()
        .and_then(|git| git.repo_root().or_raise(|| GitUnavailable))
    {
        agent_dirs.push(RepoDir::new(root).agents());
    }
    let (server, reconciler, checkouts) = CoreServer::new(
        client,
        store,
        AgentDirs::new(agent_dirs),
        archive.polling().clone(),
    )
    .await;
    let ops = Arc::new(server);
    if args.orchestrator {
        tokio::spawn(reconciler.run());
    }

    let token_key = komrade_daemon::token_key(archive.token_key()).await;
    let sessions = archive.sessions().clone();
    let recorded_sessions = sessions.ids().await;
    let fleet = FleetParts::new(
        archive.clone(),
        MeshPairing::new(mesh.clone()),
        ops.health(),
        &hostname(),
        login().as_deref(),
        &daemon_config,
        &dirs,
    )
    .or_raise(|| CmdError::failed("`workspaces_root` in [daemon] is no directory"))?;
    let workspaces = WorkspacesParts::new(archive.clone(), branch_config);
    let mail = MailParts::new(archive.clone());
    let questions_in = archive.clone();
    let bus = MemoryBus::default();
    let workspace_rows = checkouts.workspaces();
    let kept_in = dirs.archive_database();
    let control = Control::default()
        .with_journal(archive.clone(), journal)
        .await
        .or_raise(|| {
            CmdError::failed(format!(
                "The daemon does not start without its journal, which is kept in `{}`. Only when it is damaged: \
                 emptying the tables `journal_book` and `journal_entries` there begins a new journal, and leaves \
                 everything else. Where the file itself is damaged, it stays as it is until you put back a copy, of \
                 which komrade makes one in `{}` before each new version",
                kept_in.display(),
                dirs.archive_backups().display()
            ))
        })?;
    let machine_sessions = ops
        .sessions(client_in(sessions, told), GitCheckouts)
        .with_agents(AgentFiles::new(dirs.agent_files()))
        .starting_agents_with(&this_komrade)
        .with_token_key(token_key);
    let last_starts = machine_sessions.last_starts();
    let mut control = review::mounted_on(
        control,
        &dirs.config_file(),
        dirs.review_clones(),
        archive,
        checkouts,
        bus.clone(),
    )
    .await?
    .with_upkeep(&ops.health())
    .with_workspace_rows(workspace_rows)
    .with_repo_codes(RepoCodesFile::start(dirs.repo_codes()))
    .with_fleet(fleet, bus.clone())
    .await
    .or_raise(|| CmdError::failed("Failed to mount the fleet"))?
    .with_machine_sessions(machine_sessions)
    .or_raise(|| CmdError::failed("Failed to mount the sessions"))?
    .with_session_events(session_events, bus.clone());
    match recorded_sessions {
        Ok(recorded) => control = control.with_recorded_sessions(recorded),
        Err(error) => {
            tracing::warn!(%error, "the layouts of the workspaces may name sessions that ended");
        }
    }
    let control = control
        .with_workspaces(workspaces, bus.clone())
        .await
        .or_raise(|| CmdError::failed("Failed to mount the workspaces"))?
        .with_walkie_talkie(mail, bus.clone())
        .or_raise(|| CmdError::failed("Failed to mount the mail"))?
        .with_questions(questions_in, QuestionsConfig::default(), bus)
        .await
        .or_raise(|| {
            CmdError::failed(format!(
                "The daemon does not start without the questions that it keeps, in the table `questions` of `{}`",
                kept_in.display()
            ))
        })?
        .with_left_dialogs(
            DialogFiles::new(dirs.dialogs()),
            AgentFiles::new(dirs.agent_files()),
        )
        .await;
    let journal = control.journal().cloned();
    let questions = control.questions().cloned();
    // Joined once this daemon is the one listening, so a second daemon
    // never takes the first one's place on the relay, and while it already
    // serves, so nothing waits for it.
    if let Some(relay_url) = relay_url {
        tokio::spawn(join_mesh(dirs, relay_url, mesh.clone()));
    }
    let served = tokio::select! {
        served = komrade_daemon::serve_on(ops, listeners, control) => served,
        // Served meanwhile, because the command of an agent asks the daemon before it becomes the agent.
        done = async {
            stopped().await;
            end.told_to_stop(Instant::now());
            last_starts.done(AGENTS_WAIT).await
        } => {
            if let Err(error) = done {
                tracing::warn!(%error, "its session may be left with the shell alone");
            }
            Ok(())
        }
    };
    let left_of = |limit| end.left_of(limit, Instant::now());
    let leaves_the_mesh = async {
        if let Ok(mesh) = mesh.mesh() {
            // Telling the others is a courtesy; a relay that does not answer
            // must not keep the daemon from stopping.
            let _ = tokio::time::timeout(left_of(LEAVE_WAIT), mesh.shutdown()).await;
        }
    };
    let keeps_the_journal = async {
        if let Some(journal) = journal {
            journal.stop(left_of(JOURNAL_WAIT)).await;
        }
    };
    let keeps_the_questions = async {
        if let Some(questions) = questions {
            questions.stop(left_of(QUESTIONS_WAIT)).await;
        }
    };
    tokio::join!(leaves_the_mesh, keeps_the_journal, keeps_the_questions);
    served.or_raise(|| CmdError::failed("Server failed"))
}

/// Opens the database that every daemon opens first, so a second daemon stops here.
async fn open_store(database: &Path) -> Result<SqliteStore, CmdError> {
    match SqliteStore::open(database).await {
        Err(StoreError::InUse { database }) => bail!(another_daemon_has(&database)),
        opened => opened.or_raise(|| CmdError::failed("Failed to open the store")),
    }
}

async fn open_archive(
    database: &Path,
    former: &Path,
    backups: &Path,
    left: &LeftFiles,
) -> Result<Archive, CmdError> {
    match Archive::open_moving(database, former, backups, left).await {
        Err(OpenArchiveError::FormerInUse { former, .. }) => bail!(another_daemon_has(&former)),
        Err(error @ OpenArchiveError::Newer { .. }) => bail!(CmdError::ArchiveIsNewer(format!(
            "The daemon cannot start: {error}. Install the newer komrade again"
        ))),
        opened => opened.or_raise(|| CmdError::failed("The archive cannot be opened")),
    }
}

/// Where `v0.1.0` left in files what the archive has now. They stay as they are.
struct LeftFiles {
    sessions: PathBuf,
    polling: PathBuf,
}

impl FormerFiles for &LeftFiles {
    fn sessions(&self) -> std::result::Result<Vec<Session>, String> {
        sessions_left_in(&self.sessions)
    }

    fn polling(&self) -> Option<PollingChoice> {
        read_former_polling(&self.polling)
    }
}

/// The sessions that `v0.1.0` left in files, for the archive to take over. This is the only time they are read.
fn sessions_left_in(directory: &Path) -> std::result::Result<Vec<Session>, String> {
    let left = read_left_in(directory).map_err(|error| error.reason)?;
    if let Some(warning) = not_taken_over(&left) {
        tracing::warn!("{warning}");
    }
    Ok(left.sessions)
}

/// Names every file that is left out, with how many sessions are not.
fn not_taken_over(left: &LeftSessions) -> Option<String> {
    if left.unread.is_empty() {
        return None;
    }
    let files: Vec<String> = left
        .unread
        .iter()
        .map(|file| format!("`{}` ({})", file.path.display(), file.reason.trim()))
        .collect();
    Some(format!(
        "the archive takes over {} sessions, and leaves out {} files that hold no session it can read, which are never tried again: \
         {}",
        left.sessions.len(),
        files.len(),
        files.join(", ")
    ))
}

fn another_daemon_has(database: &Path) -> CmdError {
    CmdError::failed(format!(
        "Another komrade daemon still runs, and has `{}` open. If it runs as a service, `komrade daemon install`, \
         with the options it had, stops it and starts this komrade in its place. If it was started by hand, stop it with ctrl-c and start this one \
         again.",
        database.display()
    ))
}

/// The client for a repository, with its own configuration over the user's. It tells `told` that a session started in the
/// worktree it made.
fn client_in(
    sessions: SessionRecords,
    told: mpsc::UnboundedSender<SessionsEvent>,
) -> ClientIn<Machine> {
    Arc::new(move |repository| {
        let client = GlobalArgs::default().client_in(sessions.clone(), told.clone(), repository);
        client.map_err(|error| error.to_string())
    })
}

/// How long the daemon waits until the agents start whose terminals it just started. The configuration of a shell may take
/// longer, up to the twenty seconds that an agent has, but launchd kills the daemon after twenty, and what comes after
/// this needs its part of the [one end](StopEnd). An agent that asks later finds the next daemon, which does not have its
/// first message: its terminal says so.
const AGENTS_WAIT: std::time::Duration = std::time::Duration::from_secs(12);

/// How long the daemon takes to tell the other machines that it goes.
const LEAVE_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// How long the daemon waits for the last entries of the journal to be kept.
const JOURNAL_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// How long it waits for the last questions to be kept.
const QUESTIONS_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Resolves when the daemon is told to stop, so it can leave the mesh
/// before it goes.
async fn stopped() {
    use tokio::signal::unix::{SignalKind, signal};

    let Ok(mut terminated) = signal(SignalKind::terminate()) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = terminated.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

/// This program as words of my shell, which a new session runs to start its agent. It asks the daemon on `socket`,
/// whatever my shell says of another one.
fn this_komrade(socket: &Path) -> Result<String, CmdError> {
    let komrade = std::env::current_exe()
        .or_raise(|| CmdError::failed("This program does not know where it is"))?;
    let socket = std::path::absolute(socket)
        .map_err(|error| CmdError::failed(format!("The socket has no path: {error}")))?;
    Ok(format!(
        "env KOMRADE_SOCKET={} {}",
        quoted(&socket),
        quoted(&komrade)
    ))
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read};
    use std::process::{Child, Command, Stdio};

    use super::*;

    #[test]
    fn whoever_installs_the_daemon_hears_that_lingering_is_off_and_nothing_when_that_is_not_known()
    {
        let off = ends_with_my_login(Lingering::Off).unwrap();
        assert!(off.contains("after your last logout"), "{off}");
        assert!(off.ends_with(": loginctl enable-linger"), "{off}");
        assert_eq!(ends_with_my_login(Lingering::On), None);
        assert_eq!(ends_with_my_login(Lingering::NotKnown), None);
    }

    #[test]
    fn a_daemon_that_cannot_listen_names_the_option_that_changes_where() {
        let reason = "Address already in use".to_owned();
        let address = ListenError::Address {
            address: "127.0.0.1:5667".parse().unwrap(),
            reason: reason.clone(),
        };
        let socket = ListenError::Socket {
            path: "/run/daemon.sock".into(),
            reason,
        };
        for (error, place, option) in [
            (address, "127.0.0.1:5667", "`--listen`"),
            (socket, "/run/daemon.sock", "`--socket`"),
        ] {
            let said = cannot_listen(&error).to_string();
            assert!(said.contains(place) && said.contains(option), "{said}");
        }
    }

    #[test]
    fn whatever_a_stop_waits_for_it_is_over_before_launchd_kills_the_daemon() {
        let launchd_kills_after = std::time::Duration::from_secs(20);
        let (end, told) = (StopEnd::default(), Instant::now());
        end.told_to_stop(told);
        let mut now = told;

        now += end.left_of(AGENTS_WAIT, now);
        for keeps in [JOURNAL_WAIT, QUESTIONS_WAIT] {
            assert_eq!(end.left_of(keeps, now), keeps, "it keeps the last of it");
        }
        let at_once = [LEAVE_WAIT, JOURNAL_WAIT, QUESTIONS_WAIT].map(|it| end.left_of(it, now));
        now += at_once.into_iter().max().unwrap();
        now += end.left_of(crate::STOP_WAIT, now);

        assert!(now - told < launchd_kills_after, "{:?}", now - told);
    }

    /// The variable that tells [`another_daemon`] which database to hold.
    const HELD: &str = "KOMRADE_TEST_DAEMON_HELD";

    /// The other process of [`holding`]: it has the database open until its input ends.
    #[tokio::test]
    #[ignore = "another test runs it in a process of its own"]
    async fn another_daemon() {
        let Some(database) = std::env::var_os(HELD) else {
            return;
        };
        let _store = SqliteStore::open(&database).await.unwrap();
        println!("\nopen");
        std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
    }

    /// Another process, which has `database` open.
    fn holding(database: &Path) -> Child {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args(["cmd::daemon::tests::another_daemon", "--exact"])
            .args(["--ignored", "--nocapture"])
            .env(HELD, database)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let said = BufReader::new(process.stdout.take().unwrap());
        assert!(said.lines().any(|line| line.unwrap().trim() == "open"));
        process
    }

    #[tokio::test]
    async fn a_second_daemon_says_that_another_one_runs_and_how_to_take_its_place() {
        let data = tempfile::tempdir().unwrap();
        let file = |name: &str| data.path().join(name);
        let mut others = [holding(&file("komrade.db")), holding(&file("workspace.db"))];

        let store = open_store(&file("komrade.db")).await.err();
        let archive = open_archive(
            &file("archive.db"),
            &file("workspace.db"),
            &file("backups"),
            &LeftFiles {
                sessions: file("sessions"),
                polling: file("polling.toml"),
            },
        )
        .await
        .err();
        for other in &mut others {
            drop(other.stdin.take());
            other.wait().unwrap();
        }

        for (refused, database) in [(store, "komrade.db"), (archive, "workspace.db")] {
            let said = refused.unwrap().to_string();
            assert!(said.contains("Another komrade daemon still runs"), "{said}");
            assert!(said.contains(database), "{said}");
            assert!(said.contains("komrade daemon install"), "{said}");
            assert!(said.contains("with the options it had"), "{said}");
        }
        assert!(open_store(&file("komrade.db")).await.is_ok());
    }

    #[tokio::test]
    async fn a_daemon_whose_archive_a_later_komrade_wrote_ends_for_good() {
        let data = tempfile::tempdir().unwrap();
        let file = |name: &str| data.path().join(name);
        // SQLite keeps the version of its user at byte 60 of a database.
        let mut later = Vec::from(*b"SQLite format 3\0");
        later.extend([16, 0, 1, 1, 0, 64, 32, 32, 0, 0, 0, 1, 0, 0, 0, 1]);
        later.resize(4096, 0);
        later[44..48].copy_from_slice(&4_u32.to_be_bytes());
        later[56..60].copy_from_slice(&1_u32.to_be_bytes());
        later[60..64].copy_from_slice(&9_999_u32.to_be_bytes());
        // The first page is an empty table of what the database has.
        later[100] = 13;
        later[105..107].copy_from_slice(&4096_u16.to_be_bytes());
        std::fs::write(file("archive.db"), later).unwrap();

        let refused = open_archive(
            &file("archive.db"),
            &file("workspace.db"),
            &file("backups"),
            &LeftFiles {
                sessions: file("sessions"),
                polling: file("polling.toml"),
            },
        )
        .await;

        let refused = refused.err().unwrap();
        assert!(
            matches!(&*refused, CmdError::ArchiveIsNewer(_)),
            "{refused:?}"
        );
        let said = refused.to_string();
        assert!(said.contains("Install the newer komrade again"), "{said}");
    }

    #[test]
    fn one_warning_names_every_file_that_is_left_out() {
        let data = tempfile::tempdir().unwrap();
        for name in ["one.toml", "two.toml"] {
            std::fs::write(data.path().join(name), "id = ").unwrap();
        }

        let said = not_taken_over(&read_left_in(data.path()).unwrap()).unwrap();

        assert!(said.contains("takes over 0 sessions"), "{said}");
        assert!(said.contains("leaves out 2 files"), "{said}");
        for name in ["one.toml", "two.toml"] {
            let path = data.path().join(name).display().to_string();
            assert!(said.contains(&path), "{said}");
        }
        assert_eq!(not_taken_over(&LeftSessions::default()), None);
    }

    fn args() -> DaemonArgs {
        DaemonArgs {
            listen: "127.0.0.1:5667".parse().unwrap(),
            socket: None,
            orchestrator: false,
        }
    }

    #[test]
    fn a_plain_daemon_only_passes_its_listen_address() {
        assert_eq!(
            args().to_args().unwrap(),
            vec!["daemon", "--listen", "127.0.0.1:5667"]
        );
    }

    #[test]
    fn a_socket_below_where_i_am_is_carried_with_its_whole_path() {
        let args = DaemonArgs {
            socket: Some(PathBuf::from("run/k.sock")),
            ..args()
        };
        let here = std::env::current_dir().unwrap();

        let carried = args.to_args().unwrap();

        let whole = here.join("run/k.sock").display().to_string();
        assert_eq!(carried.last(), Some(&whole));
    }

    #[test]
    fn every_option_is_carried_into_the_service() {
        let args = DaemonArgs {
            listen: "0.0.0.0:9000".parse().unwrap(),
            socket: Some(PathBuf::from("/run/k.sock")),
            orchestrator: true,
        };

        assert_eq!(
            args.to_args().unwrap(),
            vec![
                "daemon",
                "--listen",
                "0.0.0.0:9000",
                "--socket",
                "/run/k.sock",
                "--orchestrator",
            ]
        );
    }
}
