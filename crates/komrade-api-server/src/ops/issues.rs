use std::future::Future;

use komrade_api_spec::{CreateIssueRequest, IssueSummary};

use crate::ServerError;

/// Issue-related operations exposed by the API.
pub trait IssuesOps: Send + Sync {
    /// List all issues.
    fn list(&self) -> impl Future<Output = Result<Vec<IssueSummary>, ServerError>> + Send;

    /// Create an issue, returning the stored form.
    fn create(
        &self,
        request: CreateIssueRequest,
    ) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send;
}
