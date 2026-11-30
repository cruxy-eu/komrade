use std::io;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_api_server::ServerOps;
use tokio::net::{TcpListener, UnixListener};
use tower_http::trace::TraceLayer;

use crate::Control;
use crate::console::Console;

/// How the daemon serves.
pub struct ServeOpts {
    /// TCP address for the console and the HTTP API, without what decides
    /// who may connect to this machine. Keep it on loopback (`127.0.0.1`)
    /// unless the API should be reachable from other hosts: it has no
    /// authentication.
    pub listen: SocketAddr,
    /// Unix socket the CLI talks to, for the whole API. Only the owning user
    /// can connect (0600).
    pub socket: PathBuf,
    /// Whether to serve the console next to the API. When false the daemon is
    /// API-only, whatever `assets` says and whether or not a bundle is embedded.
    pub console: bool,
    /// A console bundle directory to serve. When unset, the embedded bundle is
    /// served if the binary was built with `embed-console`.
    pub assets: Option<PathBuf>,
}

/// Serve the API over `ops`, plus the console, until the server stops: on
/// `opts.listen` over TCP, and on `opts.socket` for the CLI.
///
/// Only the socket proves who asks, so only there machines are paired,
/// added and removed, and only there the features of `control` are served.
///
/// `listening` is called once both are this daemon's: what must not start
/// while another daemon may be running starts there.
pub async fn serve<S: ServerOps>(
    ops: Arc<S>,
    opts: ServeOpts,
    control: Control,
    listening: impl FnOnce(),
) -> io::Result<()> {
    // Held while the daemon serves: letting go of it ends the live streams.
    let (control, _streams) = control.into_router();
    let mut owner = komrade_api_server::router(Arc::clone(&ops)).merge(control);
    let mut anyone = komrade_api_server::public_router(ops);
    if let (Some(for_owner), Some(for_anyone)) = (console(&opts), console(&opts)) {
        owner = for_owner.mount(owner);
        anyone = for_anyone.mount(anyone);
    }
    let owner = owner.layer(TraceLayer::new_for_http());
    let anyone = anyone.layer(TraceLayer::new_for_http());

    let tcp = TcpListener::bind(opts.listen).await?;
    tracing::info!("listening on {}", opts.listen);
    let unix = bind_socket(&opts.socket)?;
    tracing::info!("listening on {}", opts.socket.display());
    listening();

    tokio::try_join!(axum::serve(tcp, anyone), axum::serve(unix, owner))?;
    Ok(())
}

/// Bind the CLI socket, replacing a stale socket file but refusing to take
/// over one a running daemon still answers on.
fn bind_socket(path: &Path) -> io::Result<UnixListener> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if path.exists() {
        if std::os::unix::net::UnixStream::connect(path).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                format!("a komrade daemon is already running on {}", path.display()),
            ));
        }
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

fn console(opts: &ServeOpts) -> Option<Console<'_>> {
    if !opts.console {
        return None;
    }
    if let Some(dir) = &opts.assets {
        tracing::info!("serving console bundle from {}", dir.display());
        return Some(Console::Dir(dir));
    }
    #[cfg(feature = "embed-console")]
    {
        tracing::info!("serving the embedded console bundle");
        Some(Console::Embedded)
    }
    #[cfg(not(feature = "embed-console"))]
    {
        tracing::warn!("the console was asked for, but no bundle is embedded and no assets given");
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(console: bool, assets: Option<PathBuf>) -> ServeOpts {
        ServeOpts {
            listen: "127.0.0.1:0".parse().unwrap(),
            socket: PathBuf::from("/unused.sock"),
            console,
            assets,
        }
    }

    #[test]
    fn the_console_is_off_unless_asked_for() {
        let off = opts(false, Some(PathBuf::from("/bundle")));
        assert!(console(&off).is_none());

        let on = opts(true, Some(PathBuf::from("/bundle")));
        assert!(matches!(console(&on), Some(Console::Dir(_))));
    }

    #[tokio::test]
    async fn bind_socket_replaces_a_stale_socket_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon.sock");
        std::fs::write(&path, "").unwrap();

        let _listener = bind_socket(&path).unwrap();

        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[tokio::test]
    async fn bind_socket_refuses_a_socket_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon.sock");
        let _running = bind_socket(&path).unwrap();

        let err = bind_socket(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse);
    }
}
