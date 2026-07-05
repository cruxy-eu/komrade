//! The Command → Event contract.
//!
//! `#[command]` generates a [`Command`] impl whose associated-type bounds force
//! the success type to be an [`Event`] and the failure type to be a
//! [`FailureEvent`]; a usecase that returns anything else does not compile.

use serde::Serialize;

/// A serializable domain event describing something that happened.
pub trait Event: Serialize + Send + Sync + 'static {
    /// Stable, snake_case event name (used on the wire and for dispatch).
    const KIND: &'static str;
}

/// A failure that is both an error and an event — an outcome returned to the caller.
pub trait FailureEvent: Event + std::error::Error {}

/// A mutating usecase: succeeds with an [`Event`], fails with a [`FailureEvent`].
pub trait Command {
    type Ok: Event;
    type Err: FailureEvent;
    const NAME: &'static str;
}

/// A read-only usecase. Its success side is plain data (not an event).
pub trait Query {
    type Ok;
    type Err: std::error::Error;
    const NAME: &'static str;
}
