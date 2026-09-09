//! The Command → Event contract.
//!
//! [`Command`]'s associated-type bounds force the success type to be an
//! [`Event`]; a usecase that returns anything else does not compile.

use crate::usecases::create_issue::IssueCreatedEvent;

/// The closed set of usecase events.
///
/// Adapters map each variant onto their transport with an exhaustive `match`,
/// so adding a variant here is a compile error until every adapter handles it
/// — event drift can never silently drop an event at runtime.
#[derive(Debug, Clone, PartialEq)]
pub enum UseCaseEvent {
    /// An issue was created.
    IssueCreated(IssueCreatedEvent),
}

/// A domain event describing something that happened. Every event folds into
/// the closed [`UseCaseEvent`] set, which is what an
/// [`EventSink`](crate::EventSink) receives.
pub trait Event: Clone + Into<UseCaseEvent> + Send + Sync + 'static {}

/// A mutating usecase: succeeds with an [`Event`], fails with a plain error.
///
/// `C` is the context the command runs against; an implementation bounds it
/// with only the capability traits (`Has*` in [`crate::context`]) it uses.
pub trait Command<C> {
    type Ok: Event;
    type Error: std::error::Error + Send + Sync + 'static;

    /// Run the command against `cx`.
    fn handle(
        self,
        cx: &C,
    ) -> impl std::future::Future<Output = exn::Result<Self::Ok, Self::Error>> + Send;
}

/// A read-only usecase. Its success side is plain data (not an event).
pub trait Query {
    type Ok;
    type Err: std::error::Error;
    const NAME: &'static str;
}
