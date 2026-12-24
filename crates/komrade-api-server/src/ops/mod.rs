//! The operations the HTTP API exposes, grouped by domain.
//!
//! [`ServerOps`] is the root port; each domain hangs off it as a sub-namespace
//! (e.g. `ops.sessions().list()`), mirroring `komrade-api-client`'s
//! `client.sessions().list()` and core's `Client` accessors.
//!
//! Implemented by composition adapters in the `komrade` crate. The server stays
//! generic over these ports and never depends on `komrade_machine`.

pub mod issues;
pub mod sessions;
pub mod workflow;

use komrade_api_spec::{DaemonActivity, Event};
use tokio::sync::broadcast;

pub use issues::IssuesOps;
pub use sessions::SessionsOps;
pub use workflow::WorkflowOps;

/// Root port describing the API's domains.
pub trait ServerOps: Send + Sync + 'static {
    type Sessions: SessionsOps;
    type Issues: IssuesOps;
    type Workflow: WorkflowOps;

    /// Session-related operations.
    fn sessions(&self) -> &Self::Sessions;

    /// Issue-related operations.
    fn issues(&self) -> &Self::Issues;

    /// Workflow-related operations.
    fn workflow(&self) -> &Self::Workflow;

    /// Whether the daemon is active or idle.
    fn activity(&self) -> DaemonActivity;

    /// Whether the daemon asks GitHub for pull requests on its own.
    fn github_polling(&self) -> bool;

    /// Subscribe to the real-time event stream (for SSE).
    fn subscribe(&self) -> broadcast::Receiver<Event>;
}
