use std::future::Future;
use std::sync::Arc;

use komrade_api_server::{IssuesOps, ServerError, ServerOps, SessionsOps, WorkflowOps};
use komrade_api_spec::{self as wire, CreateIssueRequest, Event, IssueSummary, SessionSummary};
use komrade_issue::IssueRepository;
use komrade_machine::{
    Client, DefaultContext, ListSessionsOpts, OpenMode, OpenSessionOpts, RemoveSessionOpts,
    SessionEntry,
};
use komrade_store_sqlite::{SqliteCounters, SqliteIssueRepository, SqliteStore};
use komrade_workflow::Workflow;
use tokio::sync::broadcast;

use crate::convert::{self, issue_summary};
use crate::error::IntoServerError;
use crate::events::{EventBus, EventBusSink};

/// The production facade: binds [`ServerOps`]' associated types
/// to the adapters over a live core client and the on-disk store. The binary
/// builds the client and store; this type only assembles them.
pub struct CoreServer {
    sessions: CoreSessions,
    issues: CoreIssues,
    workflow: CoreWorkflow,
    events: EventBus,
}

impl CoreServer {
    pub fn new(client: Client<DefaultContext>, store: SqliteStore) -> Self {
        let events = EventBus::new();
        Self {
            sessions: CoreSessions {
                client: Arc::new(client),
                events: events.clone(),
            },
            issues: CoreIssues::new(store, events.clone()),
            workflow: CoreWorkflow,
            events,
        }
    }
}

impl ServerOps for CoreServer {
    type Sessions = CoreSessions;
    type Issues = CoreIssues;
    type Workflow = CoreWorkflow;

    fn sessions(&self) -> &CoreSessions {
        &self.sessions
    }

    fn issues(&self) -> &CoreIssues {
        &self.issues
    }

    fn workflow(&self) -> &CoreWorkflow {
        &self.workflow
    }

    fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
}

/// Session operations backed by `komrade-machine`.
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
            Ok(entries.into_iter().map(summary).collect())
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
                client
                    .open_session(&id, opts)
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
                    confirm: None,
                };
                client
                    .remove_session(&id, opts)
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
fn summary(entry: SessionEntry) -> SessionSummary {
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
}

impl CoreIssues {
    /// Build a `CoreIssues` over `store`, emitting on `events`.
    pub fn new(store: SqliteStore, events: EventBus) -> Self {
        Self { store, events }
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
    ) -> impl Future<Output = Result<(), ServerError>> + Send {
        let dispatcher = self.dispatcher();
        async move {
            let command = komrade_factory::DeleteIssueCommand {
                number: convert::domain_issue_number(number),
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
    fn dispatcher(&self) -> komrade_factory::Dispatcher<ProdContext, EventBusSink> {
        komrade_factory::Dispatcher::new(
            ProdContext {
                store: self.store.clone(),
            },
            EventBusSink::new(self.events.clone()),
        )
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
