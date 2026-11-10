use std::future::Future;

use komrade_api_spec::Overview;

use crate::ServerError;

/// The machine overview exposed by the API.
pub trait OverviewOps: Send + Sync {
    /// The sessions and workspace worktrees, as last known.
    fn get(&self) -> impl Future<Output = Result<Overview, ServerError>> + Send;
}
