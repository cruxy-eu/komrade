pub mod error;
pub mod ops;
pub mod routes;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::routing::{delete, get, post};

pub use error::ServerError;
pub use ops::{IssuesOps, ServerOps, SessionsOps, WorkflowOps};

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
        .route(
            "/issues",
            get(routes::issues::list::<S>).post(routes::issues::create::<S>),
        )
        .route("/workflow", get(routes::workflow::get::<S>))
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
    use komrade_api_spec::{
        CreateIssueRequest, IssueNumber, IssueSummary, IssueTitle, PhaseId, SessionSummary,
        Workflow,
    };

    #[derive(Default)]
    pub(crate) struct TestOps {
        sessions: TestSessions,
        issues: TestIssues,
        workflow: TestWorkflow,
    }

    #[derive(Default)]
    pub(crate) struct TestSessions;

    #[derive(Default)]
    pub(crate) struct TestIssues;

    #[derive(Default)]
    pub(crate) struct TestWorkflow;

    impl IssuesOps for TestIssues {
        #[allow(clippy::manual_async_fn)]
        fn list(
            &self,
        ) -> impl std::future::Future<Output = Result<Vec<IssueSummary>, ServerError>> + Send
        {
            async { Ok(Vec::new()) }
        }

        #[allow(clippy::manual_async_fn)]
        fn create(
            &self,
            request: CreateIssueRequest,
        ) -> impl std::future::Future<Output = Result<IssueSummary, ServerError>> + Send {
            async move {
                Ok(IssueSummary {
                    number: IssueNumber::from(1),
                    phase: request.phase.unwrap_or_else(|| PhaseId::from("backlog")),
                    title: IssueTitle::new(request.title).unwrap(),
                    description: request.description,
                })
            }
        }
    }

    impl WorkflowOps for TestWorkflow {
        #[allow(clippy::manual_async_fn)]
        fn get(&self) -> impl std::future::Future<Output = Result<Workflow, ServerError>> + Send {
            async { Ok(Workflow { phases: Vec::new() }) }
        }
    }

    impl ServerOps for TestOps {
        type Sessions = TestSessions;
        type Issues = TestIssues;
        type Workflow = TestWorkflow;

        fn sessions(&self) -> &TestSessions {
            &self.sessions
        }

        fn issues(&self) -> &TestIssues {
            &self.issues
        }

        fn workflow(&self) -> &TestWorkflow {
            &self.workflow
        }

        fn subscribe(&self) -> tokio::sync::broadcast::Receiver<komrade_api_spec::Event> {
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
