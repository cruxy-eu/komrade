//! The operations the HTTP API exposes, grouped by domain.
//!
//! [`ServerOps`] is the root port; each domain hangs off it as a sub-namespace
//! (e.g. `ops.issues().list()`).
//!
//! Implemented by composition adapters in the `komrade` crate. The server stays
//! generic over these ports and never depends on `komrade_machine`.

pub mod issues;
pub mod workflow;

use komrade_api_spec::DaemonActivity;

pub use issues::IssuesOps;
pub use workflow::WorkflowOps;

/// Root port describing the API's domains.
pub trait ServerOps: Send + Sync + 'static {
    type Issues: IssuesOps;
    type Workflow: WorkflowOps;

    /// Issue-related operations.
    fn issues(&self) -> &Self::Issues;

    /// Workflow-related operations.
    fn workflow(&self) -> &Self::Workflow;

    /// Whether the daemon is active or idle.
    fn activity(&self) -> DaemonActivity;

    /// Whether the daemon asks GitHub for pull requests on its own.
    fn github_polling(&self) -> bool;
}
