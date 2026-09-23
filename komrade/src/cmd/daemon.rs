use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Args;
use komrade::server::{CoreServer, RouterExt};
use komrade_machine::prelude::*;
use komrade_machine::{Client, ConfigResolver};

use crate::cmd::CmdError;

/// Arguments for the daemon command.
#[derive(Args)]
pub struct DaemonArgs {
    #[arg(long, env = "KOMRADE_PORT", default_value = "8080")]
    pub port: u16,

    /// Directory holding the built console bundle to serve. API-only if unset.
    #[arg(long, env = "KOMRADE_ASSETS")]
    pub assets: Option<PathBuf>,
}

pub async fn daemon(args: DaemonArgs) -> Result<(), CmdError> {
    let config =
        ConfigResolver::load(None).or_raise(|| CmdError::failed("Failed to load config"))?;
    let client =
        Client::from_config(config).or_raise(|| CmdError::failed("Failed to create client"))?;
    let store = komrade_store_sqlite::SqliteStore::open()
        .await
        .or_raise(|| CmdError::failed("Failed to open the store"))?;
    let ops = Arc::new(CoreServer::new(client, store));

    let mut app = komrade_api_server::router(ops);
    if let Some(assets) = &args.assets {
        tracing::info!("serving console bundle from {}", assets.display());
        app = app.with_console_assets(assets);
    }
    let app = app.with_tracing();

    let addr = SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("boris reporting for duty!");
    komrade_api_server::serve(addr, app)
        .await
        .or_raise(|| CmdError::failed("Server failed"))?;
    Ok(())
}
