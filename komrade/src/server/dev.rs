use std::future::Future;
use std::sync::Mutex;

use komrade_api_server::{ServerError, ServerOps, SessionsOps};
use komrade_api_spec::{Event, SessionId, SessionSummary};
use tokio::sync::broadcast;

use super::events::EventBus;

/// Dev `ServerOps` stub for `dimitri`, backed by seed data instead of core.
pub struct DevServer {
    sessions: DevSessions,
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
            events,
        }
    }
}

impl ServerOps for DevServer {
    type Sessions = DevSessions;

    fn sessions(&self) -> &DevSessions {
        &self.sessions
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
