//! The application/usecase layer: commands and queries behind the api-server.

// Allow `::komrade_usecase::*` paths to resolve inside this crate (used by the
// `#[command]` / `#[query]` proc macros which emit absolute paths).
extern crate self as komrade_usecase;

mod create_issue;
mod store;
#[cfg(test)]
mod test_support;
mod traits;

pub use create_issue::{CreateIssue, CreateIssueFailed, IssueCreatedEvent, create_issue};
pub use komrade_usecase_macros::{command, query};
pub use store::Store;
pub use traits::{Command, Event, FailureEvent, Query};
