//! The operations the HTTP API exposes, grouped by domain.
//!
//! [`ServerOps`] is the root port; each domain hangs off it as a sub-namespace
//! (e.g. `ops.sessions().list()`), mirroring `komrade-api-client`'s
//! `client.sessions().list()` and core's `Client` accessors.
//!
//! Implemented by composition adapters in the `komrade` crate. The server stays
//! generic over these ports and never depends on `komrade-core`.

pub mod sessions;
pub mod tickets;
pub mod workflow;

use komrade_api_spec::Event;
use tokio::sync::broadcast;

pub use sessions::SessionsOps;
pub use tickets::TicketsOps;
pub use workflow::WorkflowOps;

/// Root port describing the API's domains.
pub trait ServerOps: Send + Sync + 'static {
    type Sessions: SessionsOps;
    type Tickets: TicketsOps;
    type Workflow: WorkflowOps;

    /// Session-related operations.
    fn sessions(&self) -> &Self::Sessions;

    /// Ticket-related operations.
    fn tickets(&self) -> &Self::Tickets;

    /// Workflow-related operations.
    fn workflow(&self) -> &Self::Workflow;

    /// Subscribe to the real-time event stream (for SSE).
    fn subscribe(&self) -> broadcast::Receiver<Event>;
}
