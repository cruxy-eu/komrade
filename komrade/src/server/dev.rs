use std::future::Future;
use std::sync::Mutex;

use komrade_api_server::{ServerError, ServerOps, SessionsOps};
use komrade_api_spec::SessionSummary;

/// Dev `ServerOps` stub for `dimitri`, backed by seed data instead of core.
#[derive(Default)]
pub struct DevServer {
    sessions: DevSessions,
}

impl DevServer {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ServerOps for DevServer {
    type Sessions = DevSessions;

    fn sessions(&self) -> &DevSessions {
        &self.sessions
    }
}

/// Seeded session operations for local UI development, backed by mutable
/// in-memory state so removes actually take effect.
pub struct DevSessions {
    sessions: Mutex<Vec<SessionSummary>>,
}

impl Default for DevSessions {
    fn default() -> Self {
        Self {
            sessions: Mutex::new(seed()),
        }
    }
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
        self.sessions.lock().unwrap().retain(|s| s.id != id);
        async move { Ok(()) }
    }
}

fn seed() -> Vec<SessionSummary> {
    vec![
        SessionSummary {
            id: "a1b2c3d4".to_string(),
            branch: "feat/login".to_string(),
            prompt: "add login form".to_string(),
            created_at: "2026-06-25T14:32:00Z".to_string(),
            is_stale: false,
        },
        SessionSummary {
            id: "e5f6a7b8".to_string(),
            branch: "fix/api-timeout".to_string(),
            prompt: "fix the api timeout".to_string(),
            created_at: "2026-06-26T09:10:00Z".to_string(),
            is_stale: false,
        },
        SessionSummary {
            id: "0099aabb".to_string(),
            branch: "chore/cleanup".to_string(),
            prompt: "remove dead code".to_string(),
            created_at: "2026-06-20T11:00:00Z".to_string(),
            is_stale: true,
        },
    ]
}
