pub mod ops;
pub mod routes;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::routing::get;

pub use ops::ServerOps;

/// Build the application router over a `ServerOps` implementation.
///
/// `/` is intentionally not routed here: the composition root serves the
/// console bundle at the root via a fallback, so the API only owns explicit
/// paths like `/health`.
pub fn router<S: ServerOps>(ops: Arc<S>) -> Router {
    Router::new()
        .route("/health", get(routes::health::health))
        .with_state(ops)
}

/// Bind `addr` and serve a composed [`Router`] until shutdown.
///
/// Takes an already-built router so the composition root can layer extra
/// services onto [`router`] (e.g. a static console bundle) before serving.
pub async fn serve(addr: SocketAddr, app: Router) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on {addr}");
    axum::serve(listener, app).await
}

/// Empty `ServerOps` used to exercise the router in tests.
#[cfg(test)]
pub(crate) struct TestOps;

#[cfg(test)]
impl ServerOps for TestOps {}
