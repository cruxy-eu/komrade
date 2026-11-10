use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Args;
use komrade_daemon::{AgentDirs, CoreServer, ServeOpts};
use komrade_dirs::{KomradeDirs, RepoDir};
use komrade_machine::prelude::*;
use komrade_machine::{Client, ConfigResolver};

use crate::cmd::CmdError;
use crate::cmd::global::current_repo;

/// Arguments for the daemon command.
#[derive(Args)]
pub struct DaemonArgs {
    /// Address for the HTTP API (and the console, with --console). The API has
    /// no authentication, so keep it on loopback unless other hosts must reach it.
    #[arg(long, env = "KOMRADE_LISTEN", default_value = "127.0.0.1:8080")]
    pub listen: SocketAddr,

    /// Unix socket the CLI talks to [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,

    /// Also serve the web console. Off by default: the daemon is API-only.
    #[arg(long, env = "KOMRADE_CONSOLE")]
    pub console: bool,

    /// Also run the orchestrator, which works the board's issues in sessions
    /// on this machine. Off by default.
    #[arg(long, env = "KOMRADE_ORCHESTRATOR")]
    pub orchestrator: bool,

    /// Directory holding a built console bundle to serve with --console,
    /// overriding the embedded one.
    #[arg(long, env = "KOMRADE_ASSETS")]
    pub assets: Option<PathBuf>,
}

pub async fn daemon(args: DaemonArgs) -> Result<(), CmdError> {
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let config = ConfigResolver::load(None, &dirs, &current_repo())
        .or_raise(|| CmdError::failed("Failed to load config"))?;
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
    let (server, reconciler, overview) = CoreServer::new(client, store, AgentDirs::new(agent_dirs));
    let ops = Arc::new(server);
    tokio::spawn(overview.run());
    if args.orchestrator {
        tokio::spawn(reconciler.run());
    }

    let socket = args.socket.unwrap_or_else(|| dirs.socket("daemon"));
    let opts = ServeOpts {
        listen: args.listen,
        socket,
        console: args.console,
        assets: args.assets,
    };
    komrade_daemon::serve(ops, opts)
        .await
        .or_raise(|| CmdError::failed("Server failed"))?;
    Ok(())
}
