use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Args;
use komrade_daemon::{CoreServer, ServeOpts};
use komrade_machine::prelude::*;
use komrade_machine::{Client, ConfigResolver};

use crate::cmd::CmdError;

/// Arguments for the daemon command.
#[derive(Args)]
pub struct DaemonArgs {
    /// Address for the console and the HTTP API. The API has no authentication,
    /// so keep it on loopback unless other hosts must reach it.
    #[arg(long, env = "KOMRADE_LISTEN", default_value = "127.0.0.1:8080")]
    pub listen: SocketAddr,

    /// Unix socket the CLI talks to [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,

    /// Directory holding a built console bundle to serve, overriding the
    /// embedded one. API-only if unset and the console is not embedded.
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

    let socket = args
        .socket
        .or_else(|| komrade_daemon::default_socket("daemon"))
        .ok_or_raise(|| CmdError::failed("No location for the daemon socket; pass --socket"))?;
    let opts = ServeOpts {
        listen: args.listen,
        socket,
        assets: args.assets,
    };
    komrade_daemon::serve(ops, opts)
        .await
        .or_raise(|| CmdError::failed("Server failed"))?;
    Ok(())
}
