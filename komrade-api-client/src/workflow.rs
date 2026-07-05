use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::WorkflowView;

/// Getting the workflow has no endpoint-specific errors.
///
/// Uninhabited: a workflow call can only ever fail generically (see
/// [`RequestError`]).
#[derive(Debug, thiserror::Error)]
pub enum WorkflowError {}

impl ApiError for WorkflowError {
    fn from_response(_status: u16, _message: &str) -> Option<Self> {
        None
    }
}

pub struct WorkflowApi<'a>(pub(crate) &'a ApiClient);

impl WorkflowApi<'_> {
    pub async fn get(&self) -> Result<WorkflowView, RequestError<WorkflowError>> {
        self.0.get("/workflow").await
    }
}
