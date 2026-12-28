use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use komrade_control_server::ControlServerConfiguration;
use komrade_daemon::{Control, CoreIssues, Nudge, ServeOpts};
use komrade_dirs::KomradeDirs;
use komrade_events::MemoryBus;
use komrade_session::SessionStores;

mod archive;
mod dev;
mod fleet;
mod review;
mod sessions;
mod terminal;
mod workspaces;

use archive::DevArchive;
use dev::{DevServer, seed_issues};
use fleet::DevFleet;
use review::DevReview;
use sessions::DevSessions;
use workspaces::DevWorkspaces;

#[derive(Debug, Parser)]
#[command(name = "komrade-dev")]
struct Args {
    /// Address for the HTTP API.
    #[clap(long, env = "KOMRADE_LISTEN", default_value = "127.0.0.1:5667")]
    listen: SocketAddr,

    /// Unix socket the CLI talks to [default: $XDG_RUNTIME_DIR/komrade/komrade-dev.sock]
    #[clap(long)]
    socket: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    komrade_logging::init();

    let args = Args::parse();

    // Dev data lives in an in-memory store, created fresh on every start.
    let store = komrade_store_sqlite::SqliteStore::open_at(":memory:").await?;
    // No reconcile loop runs in dev, so nudges go nowhere.
    let issues = CoreIssues::new(store, Nudge::new());
    seed_issues(&issues).await;
    let ops = Arc::new(DevServer::new(issues));

    let archive = DevArchive::with(fleet::directory(), workspaces::kept());
    let workspaces = DevWorkspaces::seeded(archive.clone());
    let outside = workspaces.outside();
    let bus = MemoryBus::default();
    let token_key = komrade_daemon::token_key(archive.token_key()).await;
    let control = Control::with_review(
        ControlServerConfiguration::default(),
        DevReview::seeded(archive.clone()),
        bus.clone(),
    )
    .await?
    .with_fleet(DevFleet::seeded(archive), bus.clone())
    .await?
    .with_sessions(DevSessions::seeded(token_key))?
    .with_workspaces_and(workspaces, outside, bus)
    .await?;

    // A separate socket from the real daemon's, so both can run side by side.
    let socket = match args.socket {
        Some(socket) => socket,
        None => KomradeDirs::from_env()?.socket("komrade-dev"),
    };
    let opts = ServeOpts {
        listen: args.listen,
        socket,
    };
    komrade_daemon::serve(ops, opts, control, || {}).await?;
    Ok(())
}
