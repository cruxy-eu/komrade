use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use komrade_control_server::ControlServerConfiguration;
use komrade_daemon::{
    Control, CoreIssues, EventBus, FeatureEvent, Nudge, ServeOpts, SessionsEvent,
};
use komrade_dirs::KomradeDirs;
use komrade_events::{Bus, MemoryBus};

mod dev;
mod review;

use dev::{DevServer, seed_issues};
use review::DevReview;

#[derive(Debug, Parser)]
struct Args {
    /// Address for the console and the HTTP API.
    #[clap(long, env = "KOMRADE_LISTEN", default_value = "127.0.0.1:5667")]
    listen: SocketAddr,

    /// Unix socket the CLI talks to [default: $XDG_RUNTIME_DIR/komrade/komrade-dev.sock]
    #[clap(long)]
    socket: Option<PathBuf>,

    /// Directory holding the built console bundle to serve. API-only if unset.
    #[clap(long, env = "KOMRADE_ASSETS")]
    assets: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    komrade_logging::init();

    let args = Args::parse();

    // Dev data lives in an in-memory store, created fresh on every start.
    let events = EventBus::new();
    let store = komrade_store_sqlite::SqliteStore::open_at(":memory:").await?;
    // No reconcile loop runs in dev, so nudges go nowhere.
    let issues = CoreIssues::new(store, events.clone(), Nudge::new());
    seed_issues(&issues).await;
    let ops = Arc::new(DevServer::new(events, issues));

    let bus = MemoryBus::default();
    let control = Control::with_review(
        ControlServerConfiguration::default(),
        DevReview::seeded(),
        bus.clone(),
    )
    .await?;
    // Dev has no worktrees on disk: it states the checkouts of its seeded ones itself.
    bus.publish(FeatureEvent::Sessions(SessionsEvent::CheckoutsChanged {
        as_of: chrono::Utc::now(),
        checkouts: review::checkouts(),
    }))
    .await?;

    // A separate socket from the real daemon's, so both can run side by side.
    let socket = match args.socket {
        Some(socket) => socket,
        None => KomradeDirs::from_env()?.socket("komrade-dev"),
    };
    let opts = ServeOpts {
        listen: args.listen,
        socket,
        console: true,
        assets: args.assets,
    };
    komrade_daemon::serve(ops, opts, control, || {}).await?;
    Ok(())
}
