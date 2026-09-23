use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use komrade::server::{CoreIssues, EventBus, RouterExt};

mod dev;

use dev::{DevServer, seed_issues};

#[derive(Debug, Parser)]
struct Args {
    #[clap(long, env = "KOMRADE_PORT", default_value = "8080")]
    port: u16,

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
    let issues = CoreIssues::new(store, events.clone());
    seed_issues(&issues).await;
    let ops = Arc::new(DevServer::new(events, issues));

    let mut app = komrade_api_server::router(ops);
    if let Some(assets) = &args.assets {
        tracing::info!("serving console bundle from {}", assets.display());
        app = app.with_console_assets(assets);
    }
    let app = app.with_tracing();

    let addr = SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("dimitri reporting for duty! (dev mode)");
    komrade_api_server::serve(addr, app).await?;
    Ok(())
}
