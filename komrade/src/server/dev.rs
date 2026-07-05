use std::future::Future;
use std::sync::Mutex;

use komrade_api_server::{ServerError, ServerOps, SessionsOps, TicketsOps, WorkflowOps};
use komrade_api_spec::{
    Event, PhaseActionDto, PhaseId, PhaseView, SessionId, SessionSummary, TicketStateDto,
    TicketSummary, WorkflowView,
};
use tokio::sync::broadcast;

use super::events::EventBus;

/// Dev `ServerOps` stub for `dimitri`, backed by seed data instead of core.
pub struct DevServer {
    sessions: DevSessions,
    tickets: DevTickets,
    workflow: DevWorkflow,
    events: EventBus,
}

impl Default for DevServer {
    fn default() -> Self {
        Self::new()
    }
}

impl DevServer {
    pub fn new() -> Self {
        let events = EventBus::new();
        Self {
            sessions: DevSessions {
                sessions: Mutex::new(seed()),
                events: events.clone(),
            },
            tickets: DevTickets {
                tickets: seed_tickets(),
            },
            workflow: DevWorkflow,
            events,
        }
    }
}

impl ServerOps for DevServer {
    type Sessions = DevSessions;
    type Tickets = DevTickets;
    type Workflow = DevWorkflow;

    fn sessions(&self) -> &DevSessions {
        &self.sessions
    }

    fn tickets(&self) -> &DevTickets {
        &self.tickets
    }

    fn workflow(&self) -> &DevWorkflow {
        &self.workflow
    }

    fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
}

/// Seeded session operations for local UI development, backed by mutable
/// in-memory state so removes actually take effect.
pub struct DevSessions {
    sessions: Mutex<Vec<SessionSummary>>,
    events: EventBus,
}

impl SessionsOps for DevSessions {
    // `async fn` can't express the `+ Send` bound the generic handler needs.
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<SessionSummary>, ServerError>> + Send {
        let sessions = self.sessions.lock().unwrap().clone();
        async move { Ok(sessions) }
    }

    // No real worktrees in dev — opening is a no-op.
    #[allow(clippy::manual_async_fn)]
    fn open(&self, _id: String) -> impl Future<Output = Result<(), ServerError>> + Send {
        async move { Ok(()) }
    }

    #[allow(clippy::manual_async_fn)]
    fn remove(
        &self,
        id: String,
        _force: bool,
    ) -> impl Future<Output = Result<(), ServerError>> + Send {
        let id = SessionId::from(id);
        self.sessions.lock().unwrap().retain(|s| s.id != id);
        self.events.emit(Event::SessionRemoved { id });
        async move { Ok(()) }
    }
}

/// Seeded ticket operations for local UI development.
pub struct DevTickets {
    tickets: Vec<TicketSummary>,
}

impl TicketsOps for DevTickets {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<TicketSummary>, ServerError>> + Send {
        let tickets = self.tickets.clone();
        async move { Ok(tickets) }
    }
}

/// Workflow operations — the hardcoded default projected to the wire.
pub struct DevWorkflow;

impl WorkflowOps for DevWorkflow {
    #[allow(clippy::manual_async_fn)]
    fn get(&self) -> impl Future<Output = Result<WorkflowView, ServerError>> + Send {
        async { Ok(seed_workflow()) }
    }
}

fn seed() -> Vec<SessionSummary> {
    vec![
        SessionSummary {
            id: SessionId::from("a1b2c3d4"),
            branch: "feat/login".to_string(),
            prompt: "add login form".to_string(),
            created_at: "2026-06-25T14:32:00Z".to_string(),
            is_stale: false,
        },
        SessionSummary {
            id: SessionId::from("e5f6a7b8"),
            branch: "fix/api-timeout".to_string(),
            prompt: "fix the api timeout".to_string(),
            created_at: "2026-06-26T09:10:00Z".to_string(),
            is_stale: false,
        },
        SessionSummary {
            id: SessionId::from("0099aabb"),
            branch: "chore/cleanup".to_string(),
            prompt: "remove dead code".to_string(),
            created_at: "2026-06-20T11:00:00Z".to_string(),
            is_stale: true,
        },
    ]
}

fn seed_tickets() -> Vec<TicketSummary> {
    let ticket = |id: &str, phase: &str, title: &str, description: &str| TicketSummary {
        id: id.into(),
        phase: PhaseId::from(phase),
        title: title.into(),
        description: description.into(),
        state: TicketStateDto::Idle,
    };
    vec![
        ticket(
            "seed-1",
            "backlog",
            "Add dark mode toggle",
            "Persist the choice and respect the system preference.",
        ),
        ticket(
            "seed-2",
            "ready",
            "Rename branch helper",
            "Derive a short branch name from the ticket description.",
        ),
        ticket(
            "seed-3",
            "coding",
            "Wire session start endpoint",
            "Expose POST /sessions over the daemon so the console can start work.",
        ),
        ticket(
            "seed-4",
            "testing",
            "Cover the worktree prune path",
            "Add an integration test for pruning stale worktrees.",
        ),
    ]
}

fn seed_workflow() -> WorkflowView {
    let phase = |id: &str, name: &str, action: PhaseActionDto, auto_play: bool| PhaseView {
        id: PhaseId::from(id),
        name: name.into(),
        action,
        auto_play,
    };
    WorkflowView {
        phases: vec![
            phase("backlog", "Backlog", PhaseActionDto::None, false),
            phase("ready", "Ready", PhaseActionDto::None, false),
            phase(
                "coding",
                "Coding",
                PhaseActionDto::StartAgent {
                    agent_ids: vec!["architect".into()],
                },
                true,
            ),
            phase(
                "testing",
                "Testing",
                PhaseActionDto::RunCmd {
                    command: "cargo test".into(),
                },
                true,
            ),
            phase("done", "Done", PhaseActionDto::None, false),
        ],
    }
}
