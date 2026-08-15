//! The application/usecase layer: commands and queries behind the api-server.

// Allow `::komrade_usecase::*` paths to resolve inside this crate (used by the
// `#[command]` / `#[query]` proc macros which emit absolute paths).
extern crate self as komrade_usecase;

mod context;
mod create_issue;
mod dispatcher;
mod event_sink;
#[cfg(test)]
mod test_support;
mod traits;

pub use context::UseCaseContext;
pub use create_issue::{CreateIssueCommand, CreateIssueFailed, IssueCreatedEvent};
pub use dispatcher::Dispatcher;
pub use event_sink::EventSink;
pub use komrade_usecase_macros::{command, query};
pub use traits::{Command, Event, Query};
