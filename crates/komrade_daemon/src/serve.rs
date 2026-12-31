use std::io;
use std::net::SocketAddr;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_api_server::ServerOps;
use komrade_control_server::Peer;
use tokio::net::{TcpListener, UnixListener};
use tower_http::trace::TraceLayer;

use crate::Control;

/// How the daemon serves.
pub struct ServeOpts {
    /// TCP address for the HTTP API, without the control plane. Keep it on loopback (`127.0.0.1`)
    /// unless the API should be reachable from other hosts: it has no
    /// authentication.
    pub listen: SocketAddr,
    /// Unix socket the CLI talks to, for the API and the control plane. Only the owning user
    /// can connect (0600).
    pub socket: PathBuf,
}

/// Why a daemon has nowhere to listen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListenError {
    /// The address over TCP could not be taken: something else listens there, or this machine has no such address.
    #[error("`{address}` cannot be listened on: {reason}")]
    Address { address: SocketAddr, reason: String },
    /// The socket for the CLI could not be made, or another daemon answers on it.
    #[error("`{}` cannot be listened on: {reason}", path.display())]
    Socket { path: PathBuf, reason: String },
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
    pub async fn bind(opts: &ServeOpts) -> Result<Self, ListenError> {
        let tcp = TcpListener::bind(opts.listen).await;
        let tcp = tcp.map_err(|error| ListenError::Address {
            address: opts.listen,
            reason: error.to_string(),
        })?;
        tracing::info!("listening on {}", opts.listen);
        let unix = bind_socket(&opts.socket).map_err(|error| ListenError::Socket {
            path: opts.socket.clone(),
            reason: error.to_string(),
        })?;
        tracing::info!("listening on {}", opts.socket.display());
        Ok(Self { tcp, unix })
    }
}

/// Serve the API over `ops` until the server stops: on
/// `opts.listen` over TCP, and on `opts.socket` for the CLI.
///
/// Only the socket proves who asks, so only there the features of `control` are served, pairing with other machines
/// among them.
///
/// `listening` is called once both are this daemon's: what must not start
/// while another daemon may be running starts there.
pub async fn serve<S: ServerOps>(
    ops: Arc<S>,
    opts: ServeOpts,
    control: Control,
    listening: impl FnOnce(),
) -> io::Result<()> {
    let listeners = Listeners::bind(&opts).await.map_err(io::Error::other)?;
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
    let api = komrade_api_server::router(ops);
    let owner = api.clone().merge(control).layer(TraceLayer::new_for_http());
    let anyone = api.layer(TraceLayer::new_for_http());

    tokio::try_join!(
        axum::serve(listeners.tcp, anyone),
        axum::serve(
            listeners.unix,
            owner.into_make_service_with_connect_info::<Peer>()
        )
    )?;
    Ok(())
}

/// Bind the CLI socket, replacing a stale socket file but refusing to take
/// over one a running daemon still answers on, and to remove what is no socket.
fn bind_socket(path: &Path) -> io::Result<UnixListener> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if path.exists() {
        if !std::fs::metadata(path)?.file_type().is_socket() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("`{}` is there, and is no socket", path.display()),
            ));
        }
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
    use std::time::Duration;

    use komrade_archive_sqlite::SqliteArchive;
    use komrade_events::MemoryBus;
    use komrade_fleet::FleetStores;
    use komrade_machine::Client;
    use komrade_session::SessionStores;
    use komrade_store_sqlite::SqliteStore;
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
    use tokio::net::{TcpStream, UnixStream};

    use super::*;
    use crate::control::tests::Fleet;
    use crate::sessions::tests::Sessions;
    use crate::{AgentDirs, CoreServer};

    #[tokio::test]
    async fn bind_socket_replaces_a_stale_socket_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon.sock");
        // The file of a socket stays when nobody listens on it any more.
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());

        let _listener = bind_socket(&path).unwrap();

        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[tokio::test]
    async fn an_address_that_is_taken_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let taken = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let listen = taken.local_addr().unwrap();
        let socket = dir.path().join("daemon.sock");

        let refused = Listeners::bind(&ServeOpts { listen, socket }).await;

        let error = refused.err().unwrap();
        assert!(
            matches!(&error, ListenError::Address { address, .. } if *address == listen),
            "{error:?}"
        );
        assert!(error.to_string().contains(&listen.to_string()), "{error}");
    }

    #[tokio::test]
    async fn bind_socket_leaves_a_file_that_is_no_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes");
        std::fs::write(&path, "mine").unwrap();

        let refused = bind_socket(&path).unwrap_err();

        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
    }

    #[tokio::test]
    async fn bind_socket_refuses_a_socket_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon.sock");
        let _running = bind_socket(&path).unwrap();

        let err = bind_socket(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse);
    }

    /// The status that `stream` answers `request` with.
    async fn status(
        mut stream: impl AsyncRead + AsyncWrite + Unpin,
        request: &str,
        body: &str,
    ) -> u16 {
        let length = body.len();
        let request = format!(
            "{request} HTTP/1.1\r\nHost: komrade\r\nContent-Type: application/json\r\n\
             Content-Length: {length}\r\nConnection: close\r\n\r\n{body}"
        );
        let answered = async {
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).await.unwrap();
            answer.split(' ').nth(1).unwrap().parse().unwrap()
        };
        tokio::time::timeout(Duration::from_secs(60), answered)
            .await
            .expect("the daemon answers in time")
    }

    #[tokio::test]
    async fn over_tcp_there_is_health_and_nothing_of_the_control_plane() {
        let dir = tempfile::tempdir().unwrap();
        let archive = SqliteArchive::open(dir.path().join("archive.db"))
            .await
            .unwrap();
        let client = Client::new(Sessions::kept_in(archive.sessions().clone()));
        let store = SqliteStore::open(dir.path().join("komrade.db"))
            .await
            .unwrap();
        let (server, ..) = CoreServer::new(
            client,
            store,
            AgentDirs::default(),
            archive.polling().clone(),
        )
        .await;
        let control = Control::default()
            .with_fleet(Fleet::default(), MemoryBus::default())
            .await
            .unwrap();
        let socket = dir.path().join("daemon.sock");
        let opts = ServeOpts {
            listen: SocketAddr::from(([127, 0, 0, 1], 0)),
            socket: socket.clone(),
        };
        let listeners = Listeners::bind(&opts).await.unwrap();
        let address = listeners.tcp.local_addr().unwrap();
        tokio::spawn(serve_on(Arc::new(server), listeners, control));
        let over_tcp = async |request: &str, body: &str| {
            status(TcpStream::connect(address).await.unwrap(), request, body).await
        };
        let on_the_socket = async |request: &str, body: &str| {
            status(UnixStream::connect(&socket).await.unwrap(), request, body).await
        };

        assert_eq!(over_tcp("GET /api/health", "").await, 200);
        assert_eq!(on_the_socket("GET /api/health", "").await, 200);

        // The socket serves the operation, which is refused because this daemon is not on the mesh.
        let operations = "POST /api/fleet/operations";
        let pair = r#"{"operation":"pair-machine"}"#;
        assert_eq!(on_the_socket(operations, pair).await, 422);
        for (request, body) in [
            (operations, pair),
            ("GET /api/fleet/stream", ""),
            ("GET /api/fleet/subjects/daemon/stream", ""),
            ("POST /api/review/operations", "{}"),
            ("GET /api/review/stream", ""),
            ("POST /api/workspaces/operations", "{}"),
            ("GET /api/workspaces/stream", ""),
            ("POST /api/sessions/operations", "{}"),
            ("GET /api/sessions/stream", ""),
            ("GET /api/sessions/subjects/terminal/bytes?id=a1b2c3d4", ""),
            ("GET /api/machines", ""),
            ("POST /api/machines", "{}"),
            ("DELETE /api/machines/devbox", ""),
            ("POST /api/pair", ""),
            ("POST /api/polling", "{}"),
        ] {
            assert_eq!(over_tcp(request, body).await, 404, "{request}");
        }
        // What the old API served of the sessions is gone, on the socket too.
        for request in [
            "GET /api/sessions",
            "POST /api/sessions/a1b2c3d4/open",
            "DELETE /api/sessions/a1b2c3d4",
            "GET /api/events",
        ] {
            assert_eq!(over_tcp(request, "").await, 404, "{request}");
            assert_eq!(on_the_socket(request, "").await, 404, "{request}");
        }
    }
}
