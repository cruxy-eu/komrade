//! The operations the HTTP API exposes, grouped by domain.
//!
//! [`ServerOps`] is the root port; each domain hangs off it as a sub-namespace
//! (e.g. `ops.sessions().list()`), mirroring `komrade-api-client`'s
//! `client.sessions().list()` and core's `Client` accessors.
//!
//! Implemented by composition adapters in the `komrade` crate. The server stays
//! generic over these ports and never depends on `komrade-core`.

pub mod sessions;

use komrade_api_spec::ConsoleEvent;
use tokio::sync::broadcast;

pub use sessions::SessionsOps;

/// Root port describing the API's domains.
pub trait ServerOps: Send + Sync + 'static {
    type Sessions: SessionsOps;

    /// Session-related operations.
    fn sessions(&self) -> &Self::Sessions;

    /// Subscribe to the real-time event stream (for SSE).
    fn subscribe(&self) -> broadcast::Receiver<ConsoleEvent>;
}
