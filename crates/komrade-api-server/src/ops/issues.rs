use std::future::Future;

use komrade_api_spec::{
    CreateIssueRequest, DeleteIssueOptions, IssueNumber, IssueSummary, PhaseId, StartIssueRequest,
};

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

    /// Start work: create an issue in the workflow's entry phase, enabled.
    fn start(
        &self,
        request: StartIssueRequest,
    ) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send;

    /// Move an issue into another phase.
    fn move_to(
        &self,
        number: IssueNumber,
        phase: PhaseId,
    ) -> impl Future<Output = Result<(), ServerError>> + Send;

    /// Enable (`true`) or disable (`false`) an issue in its phase.
    fn set_enabled(
        &self,
        number: IssueNumber,
        enabled: bool,
    ) -> impl Future<Output = Result<(), ServerError>> + Send;

    /// Delete an issue, cleaning up per `options`.
    fn delete(
        &self,
        number: IssueNumber,
        options: DeleteIssueOptions,
    ) -> impl Future<Output = Result<(), ServerError>> + Send;
}
