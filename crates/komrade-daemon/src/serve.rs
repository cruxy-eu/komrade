use std::io;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_api_server::ServerOps;
use tokio::net::{TcpListener, UnixListener};
use tower_http::trace::TraceLayer;

use crate::Control;

/// How the daemon serves.
pub struct ServeOpts {
    /// TCP address for the HTTP API, without what decides
    /// who may connect to this machine. Keep it on loopback (`127.0.0.1`)
    /// unless the API should be reachable from other hosts: it has no
    /// authentication.
    pub listen: SocketAddr,
    /// Unix socket the CLI talks to, for the whole API. Only the owning user
    /// can connect (0600).
    pub socket: PathBuf,
}

/// The listeners of a daemon, bound and not yet served: once it holds them, no other daemon runs next to it.
pub struct Listeners {
    tcp: TcpListener,
    unix: UnixListener,
}

impl Listeners {
    /// Binds `opts.listen` over TCP and `opts.socket` for the CLI.
    ///
    /// # Errors
    ///
    /// Fails when either cannot be bound, also when another daemon answers on the socket.
    pub async fn bind(opts: &ServeOpts) -> io::Result<Self> {
        let tcp = TcpListener::bind(opts.listen).await?;
        tracing::info!("listening on {}", opts.listen);
        let unix = bind_socket(&opts.socket)?;
        tracing::info!("listening on {}", opts.socket.display());
        Ok(Self { tcp, unix })
    }
}

/// Serve the API over `ops` until the server stops: on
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
    let listeners = Listeners::bind(&opts).await?;
    listening();
    serve_on(ops, listeners, control).await
}

/// Serve the API over `ops` on listeners that this daemon already holds, until the server stops.
///
/// What must not start while another daemon may be running, such as opening the archive, is done between
/// [`Listeners::bind`] and this.
pub async fn serve_on<S: ServerOps>(
    ops: Arc<S>,
    listeners: Listeners,
    control: Control,
) -> io::Result<()> {
    // Held while the daemon serves: letting go of it ends the live streams.
    let (control, _streams) = control.into_router();
    let owner = komrade_api_server::router(Arc::clone(&ops))
        .merge(control)
        .layer(TraceLayer::new_for_http());
    let anyone = komrade_api_server::public_router(ops).layer(TraceLayer::new_for_http());

    tokio::try_join!(
        axum::serve(listeners.tcp, anyone),
        axum::serve(listeners.unix, owner)
    )?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
