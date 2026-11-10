use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::{Overview, RefreshOverviewRequest};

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

    /// Have the daemon look at the machine now, and measure the build
    /// directories of the worktrees in `request` again. Returns the overview
    /// after that.
    pub async fn refresh(
        &self,
        request: &RefreshOverviewRequest,
    ) -> Result<Overview, RequestError<OverviewError>> {
        self.0.post_json("/overview/refresh", request).await
    }
}
