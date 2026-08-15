//! Where a [`Command`](crate::Command)'s success [`Event`](crate::Event) goes.

use crate::Event;

/// Publishes usecase events. Implemented by the composition root to bridge
/// into whatever transport (event bus, log, etc.) the adapter uses.
pub trait EventSink {
    /// Publish `event`.
    fn publish<E: Event>(&self, event: &E);
}
