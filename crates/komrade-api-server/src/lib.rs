pub mod error;
pub mod ops;
pub mod routes;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::routing::{delete, get, post};

pub use error::ServerError;
pub use ops::{IssuesOps, MachinesOps, OverviewOps, ServerOps, SessionsOps, WorkflowOps};

/// Build the API router over a `ServerOps` implementation: everything,
/// also what only the user the daemon runs as may ask.
///
/// All API routes are nested under `/api`, leaving the root free for the
/// composition root to serve the console bundle as a fallback.
pub fn router<S: ServerOps>(ops: Arc<S>) -> Router {
    let machines = Router::new()
        .route(
            "/machines",
            get(routes::machines::list::<S>).post(routes::machines::add::<S>),
        )
        .route("/pair", post(routes::machines::pair::<S>))
        .route("/machines/{name}", delete(routes::machines::remove::<S>));
    nested(public::<S>().merge(machines), ops)
}

/// The API router without what decides who may connect to this machine:
/// for where the one asking is not known to be the user the daemon runs as.
pub fn public_router<S: ServerOps>(ops: Arc<S>) -> Router {
    nested(public::<S>(), ops)
}

fn nested<S: ServerOps>(api: Router<Arc<S>>, ops: Arc<S>) -> Router {
    Router::new().nest("/api", api.with_state(ops))
}

fn public<S: ServerOps>() -> Router<Arc<S>> {
    Router::new()
        .route("/health", get(routes::health::health::<S>))
        .route("/polling", post(routes::health::set_polling::<S>))
        .route("/events", get(routes::events::events::<S>))
        .route("/overview", get(routes::overview::get::<S>))
        .route("/overview/refresh", post(routes::overview::refresh::<S>))
        .route("/sessions", get(routes::sessions::list::<S>))
        .route("/sessions/{id}", delete(routes::sessions::remove::<S>))
        .route("/sessions/{id}/open", post(routes::sessions::open::<S>))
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
        CreateIssueRequest, DeleteIssueOptions, IssueNumber, IssueSummary, IssueTitle, Overview,
        PhaseId, SessionSummary, StartIssueRequest, Workflow,
    };

    #[derive(Default)]
    pub(crate) struct TestOps {
        sessions: TestSessions,
        issues: TestIssues,
        workflow: TestWorkflow,
        overview: TestOverview,
        machines: TestMachines,
        github_polling_off: std::sync::atomic::AtomicBool,
    }

    #[derive(Default)]
    pub(crate) struct TestMachines;

    impl MachinesOps for TestMachines {
        #[allow(clippy::manual_async_fn)]
        fn list(
            &self,
        ) -> impl std::future::Future<
            Output = Result<Vec<komrade_api_spec::MachineSummary>, ServerError>,
        > + Send {
            async {
                Ok(vec![komrade_api_spec::MachineSummary {
                    name: "devbox".to_string(),
                    id: "ab12".to_string(),
                    reachable: true,
                    outbound: true,
                    inbound: false,
                }])
            }
        }

        #[allow(clippy::manual_async_fn)]
        fn pair(
            &self,
        ) -> impl std::future::Future<Output = Result<komrade_api_spec::PairResponse, ServerError>> + Send
        {
            async {
                Ok(komrade_api_spec::PairResponse {
                    ticket: "komradeticket".to_string(),
                    expires_in_secs: 600,
                })
            }
        }

        #[allow(clippy::manual_async_fn)]
        fn add(
            &self,
            request: komrade_api_spec::AddMachineRequest,
        ) -> impl std::future::Future<
            Output = Result<komrade_api_spec::MachineSummary, ServerError>,
        > + Send {
            async move {
                Ok(komrade_api_spec::MachineSummary {
                    name: request.name,
                    id: "ab12".to_string(),
                    reachable: true,
                    outbound: true,
                    inbound: false,
                })
            }
        }

        #[allow(clippy::manual_async_fn)]
        fn remove(
            &self,
            name: String,
        ) -> impl std::future::Future<Output = Result<(), ServerError>> + Send {
            async move {
                if name == "devbox" {
                    Ok(())
                } else {
                    Err(ServerError::not_found(format!("no machine named `{name}`")))
                }
            }
        }
    }

    #[derive(Default)]
    pub(crate) struct TestOverview;

    impl OverviewOps for TestOverview {
        #[allow(clippy::manual_async_fn)]
        fn get(&self) -> impl std::future::Future<Output = Result<Overview, ServerError>> + Send {
            async {
                Ok(Overview {
                    projects: Vec::new(),
                    ungrouped: Vec::new(),
                    tmux_sessions: Vec::new(),
                })
            }
        }

        fn refresh(
            &self,
            _request: komrade_api_spec::RefreshOverviewRequest,
        ) -> impl std::future::Future<Output = Result<Overview, ServerError>> + Send {
            self.get()
        }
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
        type Sessions = TestSessions;
        type Issues = TestIssues;
        type Workflow = TestWorkflow;
        type Overview = TestOverview;
        type Machines = TestMachines;

        fn machines(&self) -> &TestMachines {
            &self.machines
        }

        fn sessions(&self) -> &TestSessions {
            &self.sessions
        }

        fn overview(&self) -> &TestOverview {
            &self.overview
        }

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
            !self
                .github_polling_off
                .load(std::sync::atomic::Ordering::Relaxed)
        }

        fn set_polling(&self, request: komrade_api_spec::PollingRequest) {
            if let Some(github) = request.github {
                self.github_polling_off
                    .store(!github, std::sync::atomic::Ordering::Relaxed);
            }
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
