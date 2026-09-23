//! The issue domain: numbered units of work placed in a workflow phase.
//!
//! An [`Issue`] is the persistent record. The board's *ticket* — a card that
//! also carries derived run-state — is a separate, view-side concept and lives
//! in the console, not here.

mod number;
pub mod numbers;
pub mod repository;
mod title;

pub use number::IssueNumber;
pub use numbers::{NextIssueNumber, NumberError};
pub use repository::{IssueRepository, IssueRepositoryError};
pub use title::{IssueTitle, IssueTitleError};

use komrade_workflow::PhaseId;

use serde::{Deserialize, Serialize};

/// A single issue: a numbered unit of work in a workflow phase.
///
/// The [`number`](Issue::number) is the identity — issues are referred to by it
/// (`#42`), so there is no separate opaque id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub number: IssueNumber,
    /// Which workflow phase the issue sits in.
    pub phase: PhaseId,
    pub title: IssueTitle,
    /// Free text; a future agent session's prompt draws from this.
    pub description: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_roundtrips_through_json() {
        let issue = Issue {
            number: IssueNumber::from(1),
            phase: PhaseId::new("backlog"),
            title: IssueTitle::new("Add dark mode").unwrap(),
            description: "Respect the system preference.".into(),
        };
        let json = serde_json::to_string(&issue).unwrap();
        let back: Issue = serde_json::from_str(&json).unwrap();
        assert_eq!(back, issue);
    }
}
