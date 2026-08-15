//! The single entry point for running a [`Command`].

use crate::{Command, EventSink, UseCaseContext};

/// Runs commands against a [`UseCaseContext`] and publishes their success
/// event to an [`EventSink`]. Failures are returned, never published — this
/// is the only place a usecase event is published.
pub struct Dispatcher<C, K> {
    context: C,
    events: K,
}

impl<C: UseCaseContext, K: EventSink> Dispatcher<C, K> {
    /// Build a dispatcher over `context`, publishing to `events`.
    pub fn new(context: C, events: K) -> Self {
        Self { context, events }
    }

    /// Run `command` and publish its success event.
    pub async fn dispatch<Cmd: Command>(&self, command: Cmd) -> exn::Result<Cmd::Ok, Cmd::Error> {
        let result = command.handle(&self.context).await;
        if let Ok(event) = &result {
            self.events.publish(event);
        }
        result
    }
}
