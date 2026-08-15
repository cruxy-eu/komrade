//! The Command → Event contract.
//!
//! `#[command]` generates a [`Command`] impl whose associated-type bounds force
//! the success type to be an [`Event`]; a usecase that returns anything else
//! does not compile.

use serde::Serialize;

use crate::UseCaseContext;

/// A serializable domain event describing something that happened.
pub trait Event: Serialize + Send + Sync + 'static {
    /// Stable, snake_case event name (used on the wire and for dispatch).
    const KIND: &'static str;
}

/// A mutating usecase: succeeds with an [`Event`], fails with a plain error.
pub trait Command {
    type Ok: Event;
    type Err: std::error::Error;

    /// Run the command against `cx`.
    fn handle<C: UseCaseContext>(
        self,
        cx: &C,
    ) -> impl std::future::Future<Output = Result<Self::Ok, Self::Err>> + Send;
}

/// A read-only usecase. Its success side is plain data (not an event).
pub trait Query {
    type Ok;
    type Err: std::error::Error;
    const NAME: &'static str;
}
