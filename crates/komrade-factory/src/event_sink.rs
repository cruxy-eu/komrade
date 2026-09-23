//! Where a [`Command`](crate::Command)'s success [`Event`](crate::Event) goes.

use crate::UseCaseEvent;

/// Publishes usecase events. Implemented by the composition root to bridge
/// into whatever transport (event bus, log, etc.) the adapter uses.
///
/// Publication is best-effort, in-process notification (e.g. for the console);
/// delivery is not guaranteed. Server-side automation must be driven from
/// durable committed state, never from this sink.
pub trait EventSink {
    /// Publish `event`.
    fn publish(&self, event: UseCaseEvent);
}
