use std::future::Future;
use std::sync::Arc;

use komrade_api_server::{ServerError, ServerOps, SessionsOps, TicketsOps, WorkflowOps};
use komrade_api_spec::{Event, SessionSummary, TicketSummary, WorkflowView};
use komrade_core::{Client, DefaultContext, ListSessionsOpts, RemoveSessionOpts, SessionEntry};
use komrade_store_sqlite::SqliteTicketRepository;
use komrade_ticket::TicketRepository;
use komrade_workflow::Workflow;
use tokio::sync::broadcast;

use super::convert::{ticket_summary, workflow_view};
use super::error::IntoServerError;
use super::events::EventBus;

/// Production `ServerOps` adapter backed by a live core client.
pub struct CoreServer {
    sessions: CoreSessions,
    tickets: CoreTickets,
    workflow: CoreWorkflow,
    events: EventBus,
}

impl CoreServer {
    pub fn new(client: Client<DefaultContext>, tickets: SqliteTicketRepository) -> Self {
        let events = EventBus::new();
        Self {
            sessions: CoreSessions {
                client: Arc::new(client),
                events: events.clone(),
            },
            tickets: CoreTickets {
                repo: Arc::new(tickets),
            },
            workflow: CoreWorkflow,
            events,
        }
    }
}

impl ServerOps for CoreServer {
    type Sessions = CoreSessions;
    type Tickets = CoreTickets;
    type Workflow = CoreWorkflow;

    fn sessions(&self) -> &CoreSessions {
        &self.sessions
    }

    fn tickets(&self) -> &CoreTickets {
        &self.tickets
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

/// Ticket operations backed by a Turso store.
pub struct CoreTickets {
    repo: Arc<SqliteTicketRepository>,
}

impl TicketsOps for CoreTickets {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<TicketSummary>, ServerError>> + Send {
        let repo = Arc::clone(&self.repo);
        async move {
            let tickets = repo
                .list()
                .await
                .map_err(|e| ServerError::internal(e.to_string()))?;
            Ok(tickets.into_iter().map(ticket_summary).collect())
        }
    }
}

/// Workflow operations — hardcoded for now.
pub struct CoreWorkflow;

impl WorkflowOps for CoreWorkflow {
    #[allow(clippy::manual_async_fn)]
    fn get(&self) -> impl Future<Output = Result<WorkflowView, ServerError>> + Send {
        async { Ok(workflow_view(Workflow::default_workflow())) }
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
