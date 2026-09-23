use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::{CreateIssueRequest, IssueSummary, ListIssuesResponse};

/// Listing issues has no endpoint-specific errors.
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
}
