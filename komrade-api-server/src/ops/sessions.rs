use std::future::Future;

use komrade_api_spec::SessionSummary;

use crate::ServerError;

/// Session-related operations exposed by the API.
pub trait SessionsOps: Send + Sync {
    /// List all sessions.
    fn list(&self) -> impl Future<Output = Result<Vec<SessionSummary>, ServerError>> + Send;
}
