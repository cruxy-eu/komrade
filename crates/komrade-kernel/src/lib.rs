//! Shared, dependency-light domain primitives for komrade.
//!
//! Grouped by domain — session, workflow, issue — and re-exported at the root
//! so consumers write `komrade_kernel::IssueNumber`.

mod issue;
mod session;
mod title;
mod workflow;

pub use issue::IssueNumber;
pub use session::SessionId;
pub use title::{IssueTitle, IssueTitleError};
pub use workflow::PhaseId;
