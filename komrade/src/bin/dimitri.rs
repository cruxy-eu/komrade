use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use komrade::server::{DevServer, with_console_assets};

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
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    let ops = Arc::new(DevServer::new());

    let mut app = komrade_api_server::router(ops);
    if let Some(assets) = &args.assets {
        tracing::info!("serving console bundle from {}", assets.display());
        app = with_console_assets(app, assets);
    }

    let addr = SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("dimitri reporting for duty! (dev mode)");
    komrade_api_server::serve(addr, app).await?;
    Ok(())
}
