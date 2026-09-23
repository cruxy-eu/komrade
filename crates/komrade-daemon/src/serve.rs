use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use komrade_api_server::ServerOps;
use tower_http::trace::TraceLayer;

use crate::console::Console;

/// How the daemon serves.
pub struct ServeOpts {
    pub addr: SocketAddr,
    /// A console bundle directory to serve. When unset, the embedded bundle is
    /// served if the binary was built with `embed-console`, otherwise the
    /// daemon is API-only.
    pub assets: Option<PathBuf>,
}

/// Serve the API over `ops`, plus the console, until the server stops.
pub async fn serve<S: ServerOps>(ops: Arc<S>, opts: ServeOpts) -> std::io::Result<()> {
    let mut app = komrade_api_server::router(ops);
    if let Some(console) = console(&opts) {
        app = console.mount(app);
    }
    let app = app.layer(TraceLayer::new_for_http());
    komrade_api_server::serve(opts.addr, app).await
}

fn console(opts: &ServeOpts) -> Option<Console<'_>> {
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
    None
}
