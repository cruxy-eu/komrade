use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use clap::Args;
use komrade_archive_sqlite::SqliteArchive;
use komrade_daemon::{AgentDirs, CoreServer, ServeOpts, Service, ServiceKind};
use komrade_dirs::{KomradeDirs, RepoDir};
use komrade_events::MemoryBus;
use komrade_machine::prelude::*;
use komrade_machine::workspace::RepoCode;
use komrade_machine::{Client, ConfigResolver};
use komrade_net::{Identity, Machines, Mesh, MeshOpts};

use crate::cmd::CmdError;
use crate::cmd::fleet::{FALLBACK_MACHINE, FleetParts};
use crate::cmd::global::current_repo;
use crate::cmd::review;
use crate::cmd::service::UserServices;
use crate::cmd::workspaces::WorkspacesParts;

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
    fn to_args(&self) -> Vec<String> {
        let mut args = vec![
            "daemon".to_string(),
            "--listen".to_string(),
            self.listen.to_string(),
        ];
        if let Some(socket) = &self.socket {
            args.push("--socket".to_string());
            args.push(socket.to_string_lossy().into_owned());
        }
        if self.orchestrator {
            args.push("--orchestrator".to_string());
        }
        args
    }

    /// The service running this binary as the daemon with these arguments.
    fn service(&self, dirs: &KomradeDirs) -> Result<Service, CmdError> {
        let program = std::env::current_exe()
            .or_raise(|| CmdError::failed("Failed to locate the komrade binary"))?;
        Ok(Service {
            kind: ServiceKind::Daemon,
            program,
            args: self.to_args(),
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
    println!("Installed and started the komrade daemon service.");
    println!("  definition: {}", definition.display());
    println!(
        "  runs:       {} {}",
        service.program.display(),
        service.args.join(" ")
    );
    if cfg!(target_os = "macos") {
        println!("  log:        {}", service.log.display());
    }
    Ok(())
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

/// Join the mesh and put this daemon's place in it in `joined`: its own key
/// and the machines it trusts, reachable through the relay at `relay_url`.
///
/// A relay that does not answer does not keep it from joining; the mesh
/// keeps trying it. When it cannot join, `joined` stays empty and the
/// daemon serves everything but its machines.
async fn join_mesh(dirs: KomradeDirs, relay_url: String, joined: Arc<OnceLock<Mesh>>) {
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
            let _ = joined.set(mesh);
        }
        Err(error) => tracing::warn!(?error, "running without the mesh: could not join it"),
    }
}

/// Writes the projects' codes where scripts read them, replacing the file
/// whole. The daemon starts without them when they cannot be written.
fn write_repo_codes(path: &Path, codes: &[RepoCode]) {
    let mut contents =
        String::from("# generated by komrade daemon from config.toml, do not edit\n");
    for RepoCode { code, repo } in codes {
        contents.push_str(&format!("{code}\t{repo}\n"));
    }
    let partial = path.with_extension("partial");
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&partial, contents))
        .and_then(|()| std::fs::rename(&partial, path));
    if let Err(error) = written {
        tracing::warn!(?error, path = %path.display(), "could not write the repo codes");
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

pub async fn daemon(args: DaemonArgs) -> Result<(), CmdError> {
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let config = ConfigResolver::load(None, &dirs, &current_repo())
        .or_raise(|| CmdError::failed("Failed to load config"))?;
    write_repo_codes(&dirs.repo_codes(), &config.projects.codes());
    let daemon_config = config.daemon.clone();
    let branch_config = config.branch.clone();
    let client = Client::from_config(config, &dirs)
        .or_raise(|| CmdError::failed("Failed to create client"))?;
    let store = komrade_store_sqlite::SqliteStore::open(dirs.database())
        .await
        .or_raise(|| CmdError::failed("Failed to open the store"))?;
    // The repository's agents override the user's.
    let mut agent_dirs = vec![dirs.agents()];
    if let Ok(root) = client
        .git()
        .and_then(|git| git.repo_root().or_raise(|| GitUnavailable))
    {
        agent_dirs.push(RepoDir::new(root).agents());
    }
    // Without a relay the daemon is local: it has no key, joins no mesh
    // and does not look at the machines it would trust.
    let relay_url = client.config().daemon.relay_url.clone();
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
    let mesh = relay_url.as_ref().map(|_| Arc::new(OnceLock::new()));
    let (server, reconciler, overview, checkouts) = CoreServer::new(
        client,
        store,
        AgentDirs::new(agent_dirs),
        dirs.polling(),
        mesh.clone(),
    );
    let ops = Arc::new(server);
    tokio::spawn(overview.run());
    if args.orchestrator {
        tokio::spawn(reconciler.run());
    }

    let socket = args.socket.unwrap_or_else(|| dirs.socket("daemon"));
    let opts = ServeOpts {
        listen: args.listen,
        socket,
    };
    // Bound before the archive is opened: once the socket is this daemon's, no other daemon has the
    // archive open, nor the database it is moved from.
    let listeners = komrade_daemon::Listeners::bind(&opts)
        .await
        .or_raise(|| CmdError::failed("The daemon cannot listen"))?;
    // An archive that cannot be opened is an error: the daemon does not run with nowhere to keep what it must not
    // lose.
    let archive =
        SqliteArchive::open_moving(dirs.archive_database(), dirs.former_workspace_database())
            .await
            .or_raise(|| CmdError::failed("The archive cannot be opened"))?;
    let fleet = FleetParts::new(archive.clone(), &hostname(), &daemon_config, &dirs)
        .or_raise(|| CmdError::failed("`workspaces_root` in [daemon] is no directory"))?;
    let workspaces = WorkspacesParts::new(archive.clone(), branch_config);
    let bus = MemoryBus::default();
    let workspace_rows = checkouts.workspaces();
    let control = review::control(
        &dirs.config_file(),
        dirs.review_clones(),
        archive,
        checkouts,
        bus.clone(),
    )
    .await?
    .with_workspace_rows(workspace_rows)
    .with_fleet(fleet, bus.clone())
    .await
    .or_raise(|| CmdError::failed("Failed to mount the fleet"))?
    .with_sessions(ops.sessions())
    .or_raise(|| CmdError::failed("Failed to mount the sessions"))?
    .with_workspaces(workspaces, bus)
    .await
    .or_raise(|| CmdError::failed("Failed to mount the workspaces"))?;
    // Joined once this daemon is the one listening, so a second daemon
    // never takes the first one's place on the relay, and while it already
    // serves, so nothing waits for it.
    if let (Some(relay_url), Some(joined)) = (relay_url, mesh.clone()) {
        tokio::spawn(join_mesh(dirs, relay_url, joined));
    }
    let served = tokio::select! {
        served = komrade_daemon::serve_on(ops, listeners, control) => served,
        () = stopped() => Ok(()),
    };
    if let Some(mesh) = mesh.as_deref().and_then(OnceLock::get) {
        // Telling the others is a courtesy; a relay that does not answer
        // must not keep the daemon from stopping.
        let _ = tokio::time::timeout(LEAVE_WAIT, mesh.shutdown()).await;
    }
    served.or_raise(|| CmdError::failed("Server failed"))
}

/// How long the daemon takes to tell the other machines that it goes.
const LEAVE_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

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

#[cfg(test)]
mod tests {
    use super::*;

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
            args().to_args(),
            vec!["daemon", "--listen", "127.0.0.1:5667"]
        );
    }

    #[test]
    fn every_option_is_carried_into_the_service() {
        let args = DaemonArgs {
            listen: "0.0.0.0:9000".parse().unwrap(),
            socket: Some(PathBuf::from("/run/k.sock")),
            orchestrator: true,
        };

        assert_eq!(
            args.to_args(),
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
