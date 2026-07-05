use std::future::Future;
use std::sync::Arc;

use komrade_api_server::{IssuesOps, ServerError, ServerOps, SessionsOps, WorkflowOps};
use komrade_api_spec::{self as wire, Event, IssueSummary, SessionSummary};
use komrade_core::{Client, DefaultContext, ListSessionsOpts, RemoveSessionOpts, SessionEntry};
use komrade_issue::IssueRepository;
use komrade_store_sqlite::SqliteIssueRepository;
use komrade_workflow::Workflow;
use tokio::sync::broadcast;

use super::convert::{self, issue_summary};
use super::error::IntoServerError;
use super::events::EventBus;

/// Production `ServerOps` adapter backed by a live core client.
pub struct CoreServer {
    sessions: CoreSessions,
    issues: CoreIssues,
    workflow: CoreWorkflow,
    events: EventBus,
}

impl CoreServer {
    pub fn new(client: Client<DefaultContext>, issues: SqliteIssueRepository) -> Self {
        let events = EventBus::new();
        Self {
            sessions: CoreSessions {
                client: Arc::new(client),
                events: events.clone(),
            },
            issues: CoreIssues { repo: issues },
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

/// Session operations backed by `komrade-core`.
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
            // sessionize shells out to tmux (blocking), so run it off the runtime.
            tokio::task::spawn_blocking(move || {
                client
                    .sessionize(&id)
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
    repo: SqliteIssueRepository,
}

impl IssuesOps for CoreIssues {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<IssueSummary>, ServerError>> + Send {
        let repo = self.repo.clone();
        async move {
            let issues = repo
                .list()
                .await
                .map_err(|e| ServerError::internal(e.to_string()))?;
            Ok(issues.into_iter().map(issue_summary).collect())
        }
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
