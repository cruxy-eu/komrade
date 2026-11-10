use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::Overview;

/// Reading the overview has no endpoint-specific errors.
///
/// Uninhabited: an overview call can only ever fail generically (see
/// [`RequestError`]).
#[derive(Debug, thiserror::Error)]
pub enum OverviewError {}

impl ApiError for OverviewError {
    fn from_response(_status: u16, _message: &str) -> Option<Self> {
        None
    }
}

pub struct OverviewApi<'a>(pub(crate) &'a ApiClient);

impl OverviewApi<'_> {
    /// The machine's sessions and workspace worktrees, as the daemon last
    /// saw them.
    pub async fn get(&self) -> Result<Overview, RequestError<OverviewError>> {
        self.0.get("/overview").await
    }
}
