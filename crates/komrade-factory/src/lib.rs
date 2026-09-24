//! The application/usecase layer: commands and queries behind the api-server.

mod context;
mod dispatcher;
mod event_sink;
#[cfg(test)]
mod test_support;
mod traits;
mod usecases;

pub use context::{HasClock, HasCounters, HasIssues, HasWorkflow};
pub use dispatcher::Dispatcher;
pub use event_sink::EventSink;
pub use traits::{Command, Event, UseCaseEvent};
pub use usecases::create_issue::{CreateIssueCommand, CreateIssueError, IssueCreatedEvent};
pub use usecases::delete_issue::{DeleteIssueCommand, DeleteIssueError, IssueDeletedEvent};
pub use usecases::finalizers::{
    AddFinalizerCommand, FinalizerAddedEvent, FinalizerError, FinalizerRemovedEvent,
    RemoveFinalizerCommand,
};
pub use usecases::move_issue::{IssueMovedEvent, MoveIssueCommand, MoveIssueError};
pub use usecases::set_issue_enabled::{
    IssueEnabledChangedEvent, SetIssueEnabledCommand, SetIssueEnabledError,
};
pub use usecases::start_issue::{StartIssueCommand, StartIssueError};
