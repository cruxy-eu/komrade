//! The operations the HTTP API exposes, grouped by domain.
//!
//! [`ServerOps`] is the root port; each domain hangs off it as a sub-namespace
//! (e.g. `ops.sessions().list()`), mirroring `komrade-api-client`'s
//! `client.sessions().list()` and core's `Client` accessors.
//!
//! Implemented by composition adapters in the `komrade` crate. The server stays
//! generic over these ports and never depends on `komrade-machine`.

pub mod issues;
pub mod machines;
pub mod overview;
pub mod sessions;
pub mod workflow;

use komrade_api_spec::{DaemonActivity, Event, PollingRequest};
use tokio::sync::broadcast;

pub use issues::IssuesOps;
pub use machines::MachinesOps;
pub use overview::OverviewOps;
pub use sessions::SessionsOps;
pub use workflow::WorkflowOps;

/// Root port describing the API's domains.
pub trait ServerOps: Send + Sync + 'static {
    type Sessions: SessionsOps;
    type Issues: IssuesOps;
    type Workflow: WorkflowOps;
    type Overview: OverviewOps;
    type Machines: MachinesOps;

    /// Session-related operations.
    fn sessions(&self) -> &Self::Sessions;

    /// The machine overview.
    fn overview(&self) -> &Self::Overview;

    /// Issue-related operations.
    fn issues(&self) -> &Self::Issues;

    /// Workflow-related operations.
    fn workflow(&self) -> &Self::Workflow;

    /// The machines the daemon trusts.
    fn machines(&self) -> &Self::Machines;

    /// Whether the daemon keeps the overview fresh right now.
    fn activity(&self) -> DaemonActivity;

    /// Whether the daemon asks GitHub for pull requests on its own.
    fn github_polling(&self) -> bool;

    /// Start or stop polling, or change whether GitHub is polled.
    fn set_polling(&self, request: PollingRequest);

    /// Subscribe to the real-time event stream (for SSE).
    fn subscribe(&self) -> broadcast::Receiver<Event>;
}
