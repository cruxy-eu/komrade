pub mod error;
pub mod ops;
pub mod routes;

use std::sync::Arc;

use axum::Router;
use axum::routing::{delete, get, post};

pub use error::ServerError;
pub use ops::{IssuesOps, ServerOps, WorkflowOps};

/// Build the API router over a `ServerOps` implementation.
///
/// All API routes are nested under `/api`.
pub fn router<S: ServerOps>(ops: Arc<S>) -> Router {
    Router::new().nest("/api", routes::<S>().with_state(ops))
}

fn routes<S: ServerOps>() -> Router<Arc<S>> {
    Router::new()
        .route("/health", get(routes::health::health::<S>))
        .route(
            "/issues",
            get(routes::issues::list::<S>).post(routes::issues::create::<S>),
        )
        .route("/issues/start", post(routes::issues::start::<S>))
        .route("/issues/{number}", delete(routes::issues::delete::<S>))
        .route("/issues/{number}/move", post(routes::issues::move_to::<S>))
        .route("/issues/{number}/enable", post(routes::issues::enable::<S>))
        .route(
            "/issues/{number}/disable",
            post(routes::issues::disable::<S>),
        )
        .route("/workflow", get(routes::workflow::get::<S>))
}

#[cfg(test)]
pub(crate) use test_support::TestOps;

/// Minimal `ServerOps` used to exercise the router in tests.
#[cfg(test)]
mod test_support {
    use super::*;
    use komrade_api_spec::{
        CreateIssueRequest, DeleteIssueOptions, IssueNumber, IssueSummary, IssueTitle, PhaseId,
        StartIssueRequest, Workflow,
    };

    #[derive(Default)]
    pub(crate) struct TestOps {
        issues: TestIssues,
        workflow: TestWorkflow,
    }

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
                    enabled: false,
                    deleted: false,
                })
            }
        }

        #[allow(clippy::manual_async_fn)]
        fn start(
            &self,
            request: StartIssueRequest,
        ) -> impl std::future::Future<Output = Result<IssueSummary, ServerError>> + Send {
            async move {
                Ok(IssueSummary {
                    number: IssueNumber::from(1),
                    phase: PhaseId::from("coding"),
                    title: IssueTitle::new(request.title).unwrap(),
                    description: request.description,
                    enabled: true,
                    deleted: false,
                })
            }
        }

        #[allow(clippy::manual_async_fn)]
        fn move_to(
            &self,
            _number: IssueNumber,
            _phase: PhaseId,
        ) -> impl std::future::Future<Output = Result<(), ServerError>> + Send {
            async { Ok(()) }
        }

        #[allow(clippy::manual_async_fn)]
        fn set_enabled(
            &self,
            _number: IssueNumber,
            _enabled: bool,
        ) -> impl std::future::Future<Output = Result<(), ServerError>> + Send {
            async { Ok(()) }
        }

        #[allow(clippy::manual_async_fn)]
        fn delete(
            &self,
            _number: IssueNumber,
            _options: DeleteIssueOptions,
        ) -> impl std::future::Future<Output = Result<(), ServerError>> + Send {
            async { Ok(()) }
        }
    }

    impl WorkflowOps for TestWorkflow {
        #[allow(clippy::manual_async_fn)]
        fn get(&self) -> impl std::future::Future<Output = Result<Workflow, ServerError>> + Send {
            async { Ok(Workflow { phases: Vec::new() }) }
        }
    }

    impl ServerOps for TestOps {
        type Issues = TestIssues;
        type Workflow = TestWorkflow;

        fn issues(&self) -> &TestIssues {
            &self.issues
        }

        fn workflow(&self) -> &TestWorkflow {
            &self.workflow
        }

        fn activity(&self) -> komrade_api_spec::DaemonActivity {
            komrade_api_spec::DaemonActivity::Active
        }

        fn github_polling(&self) -> bool {
            true
        }
    }
}
