use std::future::Future;

use komrade_api_spec::{Overview, RefreshOverviewRequest};

use crate::ServerError;

/// The machine overview exposed by the API.
pub trait OverviewOps: Send + Sync {
    /// The sessions and workspace worktrees, as last known.
    fn get(&self) -> impl Future<Output = Result<Overview, ServerError>> + Send;

    /// Search the workspace now and measure the build directories of the
    /// worktrees in `request` again; returns the overview after that.
    fn refresh(
        &self,
        request: RefreshOverviewRequest,
    ) -> impl Future<Output = Result<Overview, ServerError>> + Send;
}
