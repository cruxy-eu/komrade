use std::net::SocketAddr;
use std::sync::Arc;

use clap::Parser;
use komrade::server::CoreServer;
use komrade_core::{Client, ConfigResolver};

#[derive(Debug, Parser)]
struct Args {
    #[clap(long, env = "KOMRADE_PORT", default_value = "8080")]
    port: u16,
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

    let addr = SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("boris reporting for duty!");
    komrade_api_server::serve(addr, ops).await?;
    Ok(())
}
