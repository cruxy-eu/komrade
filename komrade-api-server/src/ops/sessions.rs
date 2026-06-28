use std::future::Future;

use komrade_api_spec::SessionSummary;

use crate::ServerError;

/// Session-related operations exposed by the API.
pub trait SessionsOps: Send + Sync {
    /// List all sessions.
    fn list(&self) -> impl Future<Output = Result<Vec<SessionSummary>, ServerError>> + Send;

    /// Open the session by id in the user's terminal (tmux).
    fn open(&self, id: String) -> impl Future<Output = Result<(), ServerError>> + Send;

    /// Remove the session by id (worktree + registry entry).
    ///
    /// `force` skips the uncommitted-changes / unpushed-commits safety checks.
    fn remove(
        &self,
        id: String,
        force: bool,
    ) -> impl Future<Output = Result<(), ServerError>> + Send;
}
