//! The sessions of `komrade-dev`, which run nowhere: opening one shows nothing.

use komrade_kernel::SessionId;
use komrade_sessions_api::{OpenSessionError, Opened};
use komrade_sessions_server::SessionsContext;

/// The seeded sessions. Opening one is written to the log, and opening another is refused as unknown.
pub struct DevSessions {
    seeded: Vec<SessionId>,
}

impl DevSessions {
    pub fn seeded(seeded: Vec<SessionId>) -> Self {
        Self { seeded }
    }
}

impl SessionsContext for DevSessions {
    async fn open(&self, id: SessionId) -> Result<Opened, OpenSessionError> {
        if self.seeded.contains(&id) {
            tracing::info!(%id, "a session would be opened");
            Ok(Opened::Shown)
        } else {
            Err(OpenSessionError::UnknownSession)
        }
    }
}
