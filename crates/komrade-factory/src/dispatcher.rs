//! The single entry point for running a [`Command`].

use crate::{Command, EventSink};

/// Runs commands against a context and publishes their success event to an
/// [`EventSink`]. Failures are returned, never published — this is the only
/// place a usecase event is published.
///
/// Publication is best-effort notification, not a delivery guarantee: the
/// command's effects are durable once `handle` returns `Ok`, the event may
/// still be lost (no subscriber, crash after commit). Reactors that must run
/// should read committed state, not this stream.
pub struct Dispatcher<C, K> {
    context: C,
    events: K,
}

impl<C, K: EventSink> Dispatcher<C, K> {
    /// Build a dispatcher over `context`, publishing to `events`.
    pub fn new(context: C, events: K) -> Self {
        Self { context, events }
    }

    /// The context commands run against, for reads.
    pub fn context(&self) -> &C {
        &self.context
    }

    /// Run `command` and publish its success event.
    pub async fn dispatch<Cmd: Command<C>>(
        &self,
        command: Cmd,
    ) -> exn::Result<Cmd::Ok, Cmd::Error> {
        let result = command.handle(&self.context).await;
        if let Ok(event) = &result {
            self.events.publish(event.clone().into());
        }
        result
    }
}
