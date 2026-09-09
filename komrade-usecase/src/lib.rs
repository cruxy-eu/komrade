//! The application/usecase layer: commands and queries behind the api-server.

mod context;
mod dispatcher;
mod event_sink;
#[cfg(test)]
mod test_support;
mod traits;
mod usecases;

pub use context::{HasCounters, HasIssues, HasWorkflow};
pub use dispatcher::Dispatcher;
pub use event_sink::EventSink;
pub use traits::{Command, Event, Query, UseCaseEvent};
pub use usecases::create_issue::{CreateIssueCommand, CreateIssueError, IssueCreatedEvent};
