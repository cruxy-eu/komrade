use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use kibernetika_controller_runtime::Nudge;
use komrade_api_server::{IssuesOps, ServerError, ServerOps, WorkflowOps};
use komrade_api_spec::{self as wire, CreateIssueRequest, IssueSummary};
use komrade_factory::{Command, Dispatcher, EventSink, UseCaseEvent};
use komrade_fleet::PollingStore;
use komrade_issue::{DeleteOptions, IssueRepository};
use komrade_machine::{Client, Context};
use komrade_orchestrator::Orchestrator;
use komrade_store_sqlite::{SqliteCounters, SqliteIssueRepository, SqliteStore};
use komrade_workflow::Workflow;
use komrade_workspaces::Checkouts;

use crate::agents::AgentDirs;
use crate::checkouts::{CheckoutReporter, sessions_of};
use crate::convert::{self, issue_summary};
use crate::error::IntoServerError;
use crate::health::PollingHealth;
use crate::machines::LocalMachine;
use crate::made_worktrees::ClientIn;
use crate::polling::Polling;
use crate::sessions::MachineSessions;

/// The production facade: binds [`ServerOps`]' associated types
/// to the adapters over a live core client and the on-disk store. The binary
/// builds the client, store and agent directories; this type only assembles
/// them.
pub struct CoreServer<C: Context> {
    client: Arc<Client<C>>,
    issues: CoreIssues,
    workflow: CoreWorkflow,
    polling: Arc<Polling>,
}

impl<C: Context + Send + Sync + 'static> CoreServer<C> {
    /// The server, plus the [`Reconciler`] that runs the board's issues on this machine, which the caller runs or not,
    /// and the [`CheckoutReporter`], which review follows for the checkouts and sessions of this machine. What it polls
    /// is kept in `polling`.
    pub async fn new(
        client: Client<C>,
        store: SqliteStore,
        agents: AgentDirs,
        polling: impl PollingStore + 'static,
    ) -> (Self, Reconciler<C>, CheckoutReporter) {
        let nudge = Nudge::new();
        let client = Arc::new(client);
        let polling = Arc::new(Polling::restore(client.config().daemon.idle_after, polling).await);
        let checkouts = CheckoutReporter::new(sessions_of(Arc::clone(&client)));
        let reconciler = Reconciler {
            orchestrator: Orchestrator::new(
                OrchestratorContext {
                    board: ProdContext {
                        store: store.clone(),
                    },
                    machine: LocalMachine::new(Arc::clone(&client)),
                    agents,
                },
                Unheard,
            ),
            nudge: nudge.clone(),
        };
        let server = Self {
            client,
            issues: CoreIssues::new(store, nudge),
            workflow: CoreWorkflow,
            polling,
        };
        (server, reconciler, checkouts)
    }
}

impl<C: Context + Send + Sync + 'static> CoreServer<C> {
    /// The sessions of this machine, as the sessions feature of the control plane opens them. The worktree of one is made
    /// with a client that `client_in` makes, and removed over `checkouts`.
    pub fn sessions<K: Checkouts>(
        &self,
        client_in: ClientIn<C>,
        checkouts: K,
    ) -> MachineSessions<C, K> {
        MachineSessions::new(Arc::clone(&self.client), client_in, checkouts)
    }

    /// How this daemon is doing and what it polls, as the fleet says it on the control plane.
    pub fn health(&self) -> PollingHealth {
        PollingHealth::new(Arc::clone(&self.polling))
    }
}

/// How often the reconcile loop sweeps when nothing nudges it.
const SWEEP_INTERVAL: Duration = Duration::from_secs(2);

/// The reconcile loop over this machine: runs each issue's phase in its
/// session, driven by a periodic sweep and nudged by board commands.
pub struct Reconciler<C: Context> {
    orchestrator: Orchestrator<OrchestratorContext<C>, Unheard>,
    nudge: Nudge,
}

impl<C: Context + Send + Sync + 'static> Reconciler<C> {
    /// Reconcile until the process ends.
    pub async fn run(self) {
        kibernetika_controller_runtime::run(self.orchestrator, self.nudge, SWEEP_INTERVAL).await
    }
}

impl<C: Context + Send + Sync + 'static> ServerOps for CoreServer<C> {
    type Issues = CoreIssues;
    type Workflow = CoreWorkflow;

    fn issues(&self) -> &CoreIssues {
        &self.issues
    }

    fn workflow(&self) -> &CoreWorkflow {
        &self.workflow
    }

    fn activity(&self) -> wire::DaemonActivity {
        if self.polling.is_idle() {
            wire::DaemonActivity::Idle
        } else {
            wire::DaemonActivity::Active
        }
    }

    fn github_polling(&self) -> bool {
        self.polling.github()
    }
}

/// Where the events of the old factory go: nothing listens to them.
struct Unheard;

impl EventSink for Unheard {
    fn publish(&self, _: UseCaseEvent) {}
}

/// Issue operations backed by the SQLite store.
pub struct CoreIssues {
    store: SqliteStore,
    nudge: Nudge,
}

impl CoreIssues {
    /// Build a `CoreIssues` over `store`, nudging the reconcile loop after every change.
    pub fn new(store: SqliteStore, nudge: Nudge) -> Self {
        Self { store, nudge }
    }
}

impl IssuesOps for CoreIssues {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<IssueSummary>, ServerError>> + Send {
        let repo = self.store.issues();
        async move {
            let issues = repo
                .list()
                .await
                .map_err(|e| ServerError::internal(e.to_string()))?;
            Ok(issues.into_iter().map(issue_summary).collect())
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn create(
        &self,
        request: CreateIssueRequest,
    ) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send {
        let dispatcher = self.dispatcher();
        async move {
            let command = komrade_factory::CreateIssueCommand {
                title: request.title,
                description: request.description,
                phase: request.phase.map(convert::domain_phase_id),
            };
            match dispatcher.dispatch(command).await {
                Ok(created) => Ok(convert::created_issue_summary(created)),
                Err(err) => Err(err.into_server_error()),
            }
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn start(
        &self,
        request: wire::StartIssueRequest,
    ) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send {
        let dispatcher = self.dispatcher();
        async move {
            let command = komrade_factory::StartIssueCommand {
                title: request.title,
                description: request.description,
            };
            dispatcher
                .dispatch(command)
                .await
                .map(convert::created_issue_summary)
                .map_err(IntoServerError::into_server_error)
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn move_to(
        &self,
        number: wire::IssueNumber,
        phase: wire::PhaseId,
    ) -> impl Future<Output = Result<(), ServerError>> + Send {
        let dispatcher = self.dispatcher();
        async move {
            let command = komrade_factory::MoveIssueCommand {
                number: convert::domain_issue_number(number),
                phase: convert::domain_phase_id(phase),
            };
            dispatcher
                .dispatch(command)
                .await
                .map(|_| ())
                .map_err(IntoServerError::into_server_error)
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn set_enabled(
        &self,
        number: wire::IssueNumber,
        enabled: bool,
    ) -> impl Future<Output = Result<(), ServerError>> + Send {
        let dispatcher = self.dispatcher();
        async move {
            let command = komrade_factory::SetIssueEnabledCommand {
                number: convert::domain_issue_number(number),
                enabled,
            };
            dispatcher
                .dispatch(command)
                .await
                .map(|_| ())
                .map_err(IntoServerError::into_server_error)
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn delete(
        &self,
        number: wire::IssueNumber,
        options: wire::DeleteIssueOptions,
    ) -> impl Future<Output = Result<(), ServerError>> + Send {
        let dispatcher = self.dispatcher();
        async move {
            let command = komrade_factory::DeleteIssueCommand {
                number: convert::domain_issue_number(number),
                options: DeleteOptions {
                    remove_worktree: options.remove_worktree,
                },
            };
            dispatcher
                .dispatch(command)
                .await
                .map(|_| ())
                .map_err(IntoServerError::into_server_error)
        }
    }
}

impl CoreIssues {
    fn dispatcher(&self) -> Board {
        Board {
            dispatcher: Dispatcher::new(
                ProdContext {
                    store: self.store.clone(),
                },
                Unheard,
            ),
            nudge: self.nudge.clone(),
        }
    }
}

/// Runs board commands, nudging the reconcile loop after each change.
struct Board {
    dispatcher: Dispatcher<ProdContext, Unheard>,
    nudge: Nudge,
}

impl Board {
    async fn dispatch<Cmd: Command<ProdContext>>(
        &self,
        command: Cmd,
    ) -> exn::Result<Cmd::Ok, Cmd::Error> {
        let result = self.dispatcher.dispatch(command).await;
        if result.is_ok() {
            self.nudge.nudge();
        }
        result
    }
}

/// Adapts `SqliteStore` to the usecase capability traits (`Has*`), keeping
/// `komrade-store-sqlite` free of any usecase-layer dependency.
struct ProdContext {
    store: SqliteStore,
}

impl komrade_factory::HasIssues for ProdContext {
    type Issues = SqliteIssueRepository;
    fn issues(&self) -> SqliteIssueRepository {
        self.store.issues()
    }
}

impl komrade_factory::HasCounters for ProdContext {
    type Counters = SqliteCounters;
    fn counters(&self) -> SqliteCounters {
        self.store.counters()
    }
}

impl komrade_factory::HasWorkflow for ProdContext {
    fn workflow(&self) -> Workflow {
        Workflow::default_workflow()
    }
}

impl komrade_factory::HasClock for ProdContext {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// The orchestrator's context: the board, this machine and the agents.
struct OrchestratorContext<C: Context> {
    board: ProdContext,
    machine: LocalMachine<C>,
    agents: AgentDirs,
}

impl<C: Context + Send + Sync + 'static> komrade_factory::HasIssues for OrchestratorContext<C> {
    type Issues = SqliteIssueRepository;
    fn issues(&self) -> SqliteIssueRepository {
        self.board.store.issues()
    }
}

impl<C: Context + Send + Sync + 'static> komrade_factory::HasWorkflow for OrchestratorContext<C> {
    fn workflow(&self) -> Workflow {
        self.board.workflow()
    }
}

impl<C: Context + Send + Sync + 'static> komrade_orchestrator::HasMachines
    for OrchestratorContext<C>
{
    type Machines = LocalMachine<C>;
    fn machines(&self) -> LocalMachine<C> {
        self.machine.clone()
    }
}

impl<C: Context + Send + Sync + 'static> komrade_orchestrator::HasAgents
    for OrchestratorContext<C>
{
    type Agents = AgentDirs;
    fn agents(&self) -> AgentDirs {
        self.agents.clone()
    }
}

/// Workflow operations — hardcoded for now.
pub struct CoreWorkflow;

impl WorkflowOps for CoreWorkflow {
    #[allow(clippy::manual_async_fn)]
    fn get(&self) -> impl Future<Output = Result<wire::Workflow, ServerError>> + Send {
        async { Ok(convert::workflow(Workflow::default_workflow())) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::tests::Sessions;

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn core_server_is_send_and_sync() {
        assert_send::<CoreServer<Sessions>>();
        assert_sync::<CoreServer<Sessions>>();
    }
}
