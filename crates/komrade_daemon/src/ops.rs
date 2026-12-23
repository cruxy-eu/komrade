use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use kibernetika_controller_runtime::Nudge;
use komrade_api_server::{IssuesOps, ServerError, ServerOps, SessionsOps, WorkflowOps};
use komrade_api_spec::{self as wire, CreateIssueRequest, Event, IssueSummary, SessionSummary};
use komrade_factory::{Command, Dispatcher};
use komrade_issue::{DeleteOptions, IssueRepository};
use komrade_machine::workspace::WorkspaceCache;
use komrade_machine::{
    Caller, Client, DefaultContext, ListSessionsOpts, OpenMode, OpenSessionOpts, RemoveSessionOpts,
    SessionEntry, SessionOnMachine,
};
use komrade_orchestrator::Orchestrator;
use komrade_store_sqlite::{SqliteCounters, SqliteIssueRepository, SqliteStore};
use komrade_workflow::Workflow;
use komrade_workspaces::Checkouts;
use tokio::sync::broadcast;

use crate::agents::AgentDirs;
use crate::checkouts::CheckoutReporter;
use crate::convert::{self, issue_summary};
use crate::error::IntoServerError;
use crate::events::{EventBus, EventBusSink};
use crate::health::PollingHealth;
use crate::machines::LocalMachine;
use crate::made_worktrees::ClientIn;
use crate::mesh::{CoreMachines, MeshPlace};
use crate::overview::{CoreOverview, OverviewRefresher};
use crate::polling::Polling;
use crate::sessions::MachineSessions;

/// The production facade: binds [`ServerOps`]' associated types
/// to the adapters over a live core client and the on-disk store. The binary
/// builds the client, store and agent directories; this type only assembles
/// them.
pub struct CoreServer {
    sessions: CoreSessions,
    issues: CoreIssues,
    workflow: CoreWorkflow,
    overview: CoreOverview,
    machines: CoreMachines,
    polling: Arc<Polling>,
    events: EventBus,
}

impl CoreServer {
    /// The server, plus the [`Reconciler`] that runs the board's issues on
    /// this machine, the [`OverviewRefresher`] that keeps the overview
    /// fresh and the [`CheckoutReporter`], which review follows for the
    /// worktrees the overview knows; the caller decides which of them to run. What it polls is
    /// kept in the file at `polling`. `mesh` is its place among the other
    /// machines; while it has none it serves everything but them.
    pub fn new(
        client: Client<DefaultContext>,
        store: SqliteStore,
        agents: AgentDirs,
        polling: PathBuf,
        mesh: MeshPlace,
    ) -> (Self, Reconciler, OverviewRefresher, CheckoutReporter) {
        let events = EventBus::new();
        let nudge = Nudge::new();
        let client = Arc::new(client);
        let workspace = Arc::new(WorkspaceCache::new(client.config()));
        let pull_requests = Arc::new(komrade_github::PullRequests::default());
        let polling = Arc::new(Polling::restore(client.config().daemon.idle_after, polling));
        let checkouts = CheckoutReporter::new(Arc::clone(&client), Arc::clone(&workspace), &events);
        let refresher = OverviewRefresher::new(
            Arc::clone(&client),
            Arc::clone(&workspace),
            Arc::clone(&pull_requests),
            Arc::clone(&polling),
            events.clone(),
        );
        let reconciler = Reconciler {
            orchestrator: Orchestrator::new(
                OrchestratorContext {
                    board: ProdContext {
                        store: store.clone(),
                    },
                    machine: LocalMachine::new(Arc::clone(&client)),
                    agents,
                },
                EventBusSink::new(events.clone()),
            ),
            nudge: nudge.clone(),
        };
        let server = Self {
            overview: CoreOverview::new(
                Arc::clone(&client),
                workspace,
                pull_requests,
                Arc::clone(&polling),
                events.clone(),
            ),
            sessions: CoreSessions {
                client,
                events: events.clone(),
            },
            issues: CoreIssues::new(store, events.clone(), nudge),
            workflow: CoreWorkflow,
            machines: CoreMachines::new(mesh),
            polling,
            events,
        };
        (server, reconciler, refresher, checkouts)
    }
}

impl CoreServer {
    /// The sessions of this machine, as the sessions feature of the control plane opens them. The worktree of one is made
    /// with a client that `client_in` makes, and removed over `checkouts`.
    pub fn sessions<K: Checkouts>(
        &self,
        client_in: ClientIn<DefaultContext>,
        checkouts: K,
    ) -> MachineSessions<DefaultContext, K> {
        MachineSessions::new(Arc::clone(&self.sessions.client), client_in, checkouts)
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
pub struct Reconciler {
    orchestrator: Orchestrator<OrchestratorContext, EventBusSink>,
    nudge: Nudge,
}

impl Reconciler {
    /// Reconcile until the process ends.
    pub async fn run(self) {
        kibernetika_controller_runtime::run(self.orchestrator, self.nudge, SWEEP_INTERVAL).await
    }
}

impl ServerOps for CoreServer {
    type Sessions = CoreSessions;
    type Issues = CoreIssues;
    type Workflow = CoreWorkflow;
    type Overview = CoreOverview;
    type Machines = CoreMachines;

    fn machines(&self) -> &CoreMachines {
        &self.machines
    }

    fn sessions(&self) -> &CoreSessions {
        &self.sessions
    }

    fn overview(&self) -> &CoreOverview {
        &self.overview
    }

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

    fn set_polling(&self, request: wire::PollingRequest) {
        match request.running {
            Some(true) => {
                self.polling.read();
            }
            Some(false) => self.polling.stop(),
            None => {}
        }
        if let Some(github) = request.github {
            self.polling.set_github(github);
        }
    }

    fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
}

/// Session operations backed by `komrade_machine`.
pub struct CoreSessions {
    client: Arc<Client<DefaultContext>>,
    events: EventBus,
}

impl SessionsOps for CoreSessions {
    // `async fn` can't express the `+ Send` bound the generic handler needs.
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<SessionSummary>, ServerError>> + Send {
        let client = Arc::clone(&self.client);
        async move {
            let entries = client
                .list_sessions(ListSessionsOpts::default())
                .await
                .map_err(IntoServerError::into_server_error)?;
            Ok(entries.into_iter().map(session_summary).collect())
        }
    }

    // `async fn` can't express the `+ Send` bound the generic handler needs.
    #[allow(clippy::manual_async_fn)]
    fn open(&self, id: String) -> impl Future<Output = Result<(), ServerError>> + Send {
        let client = Arc::clone(&self.client);
        async move {
            // Opening shells out to tmux (blocking), so run it off the runtime.
            tokio::task::spawn_blocking(move || {
                let opts = OpenSessionOpts {
                    mode: OpenMode::Switch,
                    focus_terminal: true,
                };
                tokio::runtime::Handle::current()
                    .block_on(client.open_session(&id, opts))
                    .map(|_| ())
                    .map_err(IntoServerError::into_server_error)
            })
            .await
            .map_err(IntoServerError::into_server_error)?
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn remove(
        &self,
        id: String,
        force: bool,
    ) -> impl Future<Output = Result<(), ServerError>> + Send {
        let client = Arc::clone(&self.client);
        let events = self.events.clone();
        async move {
            let removed_id = id.clone();
            // remove_session touches git/registry (blocking).
            tokio::task::spawn_blocking(move || {
                let opts = RemoveSessionOpts {
                    force,
                    caller: Caller::Elsewhere,
                };
                tokio::runtime::Handle::current()
                    .block_on(client.remove_session(&id, opts))
                    .map(|_| ())
                    .map_err(IntoServerError::into_server_error)
            })
            .await
            .map_err(IntoServerError::into_server_error)??;

            events.emit(Event::SessionRemoved {
                id: removed_id.into(),
            });
            Ok(())
        }
    }
}

/// Project a core [`SessionEntry`] onto the wire [`SessionSummary`].
pub(crate) fn session_summary(entry: SessionEntry) -> SessionSummary {
    let session = entry.session;
    SessionSummary {
        id: session.id.clone(),
        branch: session.branch.clone(),
        prompt: session.prompt.clone(),
        created_at: session.created_at.to_rfc3339(),
        is_stale: session.is_stale(),
    }
}

/// Issue operations backed by the SQLite store.
pub struct CoreIssues {
    store: SqliteStore,
    events: EventBus,
    nudge: Nudge,
}

impl CoreIssues {
    /// Build a `CoreIssues` over `store`, emitting on `events` and nudging
    /// the reconcile loop after every change.
    pub fn new(store: SqliteStore, events: EventBus, nudge: Nudge) -> Self {
        Self {
            store,
            events,
            nudge,
        }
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
                EventBusSink::new(self.events.clone()),
            ),
            nudge: self.nudge.clone(),
        }
    }
}

/// Runs board commands, nudging the reconcile loop after each change.
struct Board {
    dispatcher: Dispatcher<ProdContext, EventBusSink>,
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
struct OrchestratorContext {
    board: ProdContext,
    machine: LocalMachine,
    agents: AgentDirs,
}

impl komrade_factory::HasIssues for OrchestratorContext {
    type Issues = SqliteIssueRepository;
    fn issues(&self) -> SqliteIssueRepository {
        self.board.store.issues()
    }
}

impl komrade_factory::HasWorkflow for OrchestratorContext {
    fn workflow(&self) -> Workflow {
        self.board.workflow()
    }
}

impl komrade_orchestrator::HasMachines for OrchestratorContext {
    type Machines = LocalMachine;
    fn machines(&self) -> LocalMachine {
        self.machine.clone()
    }
}

impl komrade_orchestrator::HasAgents for OrchestratorContext {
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

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn core_server_is_send_and_sync() {
        assert_send::<CoreServer>();
        assert_sync::<CoreServer>();
    }
}
