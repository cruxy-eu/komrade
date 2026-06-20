pub mod ops;
pub mod routes;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::routing::get;

pub use ops::ServerOps;

/// Build the application router over a `ServerOps` implementation.
pub fn router<S: ServerOps>(ops: Arc<S>) -> Router {
    Router::new()
        .route("/", get(routes::index::index))
        .route("/health", get(routes::health::health))
        .with_state(ops)
}

/// Bind `addr` and serve the router until shutdown.
pub async fn serve<S: ServerOps>(addr: SocketAddr, ops: Arc<S>) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on {addr}");
    axum::serve(listener, router(ops)).await
}

/// Empty `ServerOps` used to exercise the router in tests.
#[cfg(test)]
pub(crate) struct TestOps;

#[cfg(test)]
impl ServerOps for TestOps {}
