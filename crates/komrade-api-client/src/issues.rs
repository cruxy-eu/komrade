use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::{
    CreateIssueRequest, DeleteIssueOptions, IssueNumber, IssueSummary, ListIssuesResponse,
    MoveIssueRequest, PhaseId, StartIssueRequest,
};

/// Issue endpoints have no endpoint-specific errors.
///
/// Uninhabited: an issues call can only ever fail generically (see
/// [`RequestError`]).
#[derive(Debug, thiserror::Error)]
pub enum IssuesError {}

impl ApiError for IssuesError {
    fn from_response(_status: u16, _message: &str) -> Option<Self> {
        None
    }
}

pub struct IssuesApi<'a>(pub(crate) &'a ApiClient);

impl IssuesApi<'_> {
    pub async fn list(&self) -> Result<ListIssuesResponse, RequestError<IssuesError>> {
        self.0.get("/issues").await
    }

    pub async fn create(
        &self,
        request: &CreateIssueRequest,
    ) -> Result<IssueSummary, RequestError<IssuesError>> {
        self.0.post_json("/issues", request).await
    }

    /// Start work: an enabled issue in the workflow's entry phase.
    pub async fn start(
        &self,
        request: &StartIssueRequest,
    ) -> Result<IssueSummary, RequestError<IssuesError>> {
        self.0.post_json("/issues/start", request).await
    }

    /// Move an issue into another phase.
    pub async fn move_to(
        &self,
        number: IssueNumber,
        phase: PhaseId,
    ) -> Result<(), RequestError<IssuesError>> {
        self.0
            .post_body(
                &format!("/issues/{number}/move"),
                &MoveIssueRequest { phase },
            )
            .await
    }

    /// Enable an issue in its phase.
    pub async fn enable(&self, number: IssueNumber) -> Result<(), RequestError<IssuesError>> {
        self.0.post_empty(&format!("/issues/{number}/enable")).await
    }

    /// Disable an issue in its phase.
    pub async fn disable(&self, number: IssueNumber) -> Result<(), RequestError<IssuesError>> {
        self.0
            .post_empty(&format!("/issues/{number}/disable"))
            .await
    }

    /// Delete an issue, cleaning up per `options`.
    pub async fn delete(
        &self,
        number: IssueNumber,
        options: DeleteIssueOptions,
    ) -> Result<(), RequestError<IssuesError>> {
        let remove_worktree = options.remove_worktree;
        self.0
            .delete(&format!(
                "/issues/{number}?remove_worktree={remove_worktree}"
            ))
            .await
    }
}
