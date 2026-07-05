use std::future::Future;

use komrade_api_spec::IssueSummary;

use crate::ServerError;

/// Issue-related operations exposed by the API.
pub trait IssuesOps: Send + Sync {
    /// List all issues.
    fn list(&self) -> impl Future<Output = Result<Vec<IssueSummary>, ServerError>> + Send;
}
