pub mod error;
pub mod ops;
pub mod routes;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::routing::{delete, get, post};

pub use error::ServerError;
pub use ops::{ServerOps, SessionsOps};

/// Build the API router over a `ServerOps` implementation.
///
/// All API routes are nested under `/api`, leaving the root free for the
/// composition root to serve the console bundle as a fallback.
pub fn router<S: ServerOps>(ops: Arc<S>) -> Router {
    let api = Router::new()
        .route("/health", get(routes::health::health))
        .route("/events", get(routes::events::events::<S>))
        .route("/sessions", get(routes::sessions::list::<S>))
        .route("/sessions/{id}", delete(routes::sessions::remove::<S>))
        .route("/sessions/{id}/open", post(routes::sessions::open::<S>))
        .with_state(ops);
    Router::new().nest("/api", api)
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

#[cfg(test)]
pub(crate) use test_support::TestOps;

/// Minimal `ServerOps` used to exercise the router in tests.
#[cfg(test)]
mod test_support {
    use super::*;
    use komrade_api_spec::SessionSummary;

    #[derive(Default)]
    pub(crate) struct TestOps {
        sessions: TestSessions,
    }

    #[derive(Default)]
    pub(crate) struct TestSessions;

    impl ServerOps for TestOps {
        type Sessions = TestSessions;

        fn sessions(&self) -> &TestSessions {
            &self.sessions
        }

        fn subscribe(&self) -> tokio::sync::broadcast::Receiver<komrade_api_spec::ConsoleEvent> {
            tokio::sync::broadcast::channel(1).1
        }
    }

    impl SessionsOps for TestSessions {
        // `async fn` can't express the `+ Send` bound the generic handler needs.
        #[allow(clippy::manual_async_fn)]
        fn list(
            &self,
        ) -> impl std::future::Future<Output = Result<Vec<SessionSummary>, ServerError>> + Send
        {
            async { Ok(Vec::new()) }
        }

        #[allow(clippy::manual_async_fn)]
        fn open(
            &self,
            _id: String,
        ) -> impl std::future::Future<Output = Result<(), ServerError>> + Send {
            async { Ok(()) }
        }

        #[allow(clippy::manual_async_fn)]
        fn remove(
            &self,
            _id: String,
            _force: bool,
        ) -> impl std::future::Future<Output = Result<(), ServerError>> + Send {
            async { Ok(()) }
        }
    }
}
