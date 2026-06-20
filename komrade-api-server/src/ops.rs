//! The operations the HTTP API exposes.
//!
//! Implemented by composition adapters in the `komrade` crate.
//! The server stays generic over this port and never depends on `komrade-core`.

/// Port describing the operations the API surface can perform.
///
/// Empty for now: `/` and `/health` need no operations.
/// It grows one method per data endpoint as the API surface lands.
pub trait ServerOps: Send + Sync + 'static {}
