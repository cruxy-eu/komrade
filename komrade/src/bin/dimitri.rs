use std::net::SocketAddr;
use std::sync::Arc;

use clap::Parser;
use komrade::server::DevServer;

#[derive(Debug, Parser)]
struct Args {
    #[clap(long, env = "KOMRADE_PORT", default_value = "3000")]
    port: u16,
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
    let ops = Arc::new(DevServer);

    let addr = SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("dimitri reporting for duty! (dev mode)");
    komrade_api_server::serve(addr, ops).await?;
    Ok(())
}
