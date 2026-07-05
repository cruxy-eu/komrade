use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use komrade::server::{CoreServer, RouterExt};
use komrade_core::{Client, ConfigResolver};

#[derive(Debug, Parser)]
struct Args {
    #[clap(long, env = "KOMRADE_PORT", default_value = "8080")]
    port: u16,

    /// Directory holding the built console bundle to serve. API-only if unset.
    #[clap(long, env = "KOMRADE_ASSETS")]
    assets: Option<PathBuf>,

    /// Path to the Turso ticket database (created if absent).
    #[clap(long, env = "KOMRADE_DATABASE", default_value = "komrade.db")]
    database: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    komrade_logging::init();

    let args = Args::parse();
    let config = ConfigResolver::load(None)?;
    let client = Client::from_config(config)?;
    let tickets = komrade_store_sqlite::SqliteTicketRepository::open(&args.database).await?;
    let ops = Arc::new(CoreServer::new(client, tickets));

    let mut app = komrade_api_server::router(ops);
    if let Some(assets) = &args.assets {
        tracing::info!("serving console bundle from {}", assets.display());
        app = app.with_console_assets(assets);
    }
    let app = app.with_tracing();

    let addr = SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("boris reporting for duty!");
    komrade_api_server::serve(addr, app).await?;
    Ok(())
}
