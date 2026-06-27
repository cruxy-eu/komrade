use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use komrade::server::{CoreServer, with_console_assets};
use komrade_core::{Client, ConfigResolver};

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
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let args = Args::parse();
    let config = ConfigResolver::load(None)?;
    let client = Client::from_config(config)?;
    let ops = Arc::new(CoreServer::new(client));

    let mut app = komrade_api_server::router(ops);
    if let Some(assets) = &args.assets {
        tracing::info!("serving console bundle from {}", assets.display());
        app = with_console_assets(app, assets);
    }

    let addr = SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("boris reporting for duty!");
    komrade_api_server::serve(addr, app).await?;
    Ok(())
}
