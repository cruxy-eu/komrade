use std::future::Future;

use komrade_api_spec::Workflow;

use crate::ServerError;

/// Workflow-related operations exposed by the API.
pub trait WorkflowOps: Send + Sync {
    /// Get the (currently hardcoded) workflow.
    fn get(&self) -> impl Future<Output = Result<Workflow, ServerError>> + Send;
}
