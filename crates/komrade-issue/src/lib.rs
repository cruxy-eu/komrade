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

use komrade_workflow::{Phase, PhaseId};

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
    /// Whether the issue should be worked on in its phase: the desired state
    /// the orchestrator acts on (start the phase's action, or stop it).
    #[serde(default)]
    pub enabled: bool,
}

impl Issue {
    /// Move the issue into `phase`. Entering a phase enables the issue exactly
    /// when that phase auto-plays; otherwise it waits there, disabled.
    pub fn enter(&mut self, phase: &Phase) {
        self.phase = phase.id.clone();
        self.enabled = phase.auto_play;
    }

    /// Ask for the issue to be worked on in its current phase.
    pub fn enable(&mut self) {
        self.enabled = true;
    }

    /// Stop working on the issue, leaving it in its phase.
    pub fn disable(&mut self) {
        self.enabled = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_workflow::Workflow;

    fn issue() -> Issue {
        Issue {
            number: IssueNumber::from(1),
            phase: PhaseId::new("backlog"),
            title: IssueTitle::new("Add dark mode").unwrap(),
            description: "Respect the system preference.".into(),
            enabled: false,
        }
    }

    #[test]
    fn issue_roundtrips_through_json() {
        let issue = issue();
        let json = serde_json::to_string(&issue).unwrap();
        let back: Issue = serde_json::from_str(&json).unwrap();
        assert_eq!(back, issue);
    }

    #[test]
    fn entering_an_auto_play_phase_plays_the_issue() {
        let workflow = Workflow::default_workflow();
        let mut issue = issue();
        issue.enter(workflow.phase(&PhaseId::new("coding")).unwrap());
        assert_eq!(issue.phase, PhaseId::new("coding"));
        assert!(issue.enabled);
    }

    #[test]
    fn entering_a_manual_phase_disables_the_issue() {
        let workflow = Workflow::default_workflow();
        let mut issue = issue();
        issue.enable();
        issue.enter(workflow.phase(&PhaseId::new("ready")).unwrap());
        assert!(!issue.enabled);
    }

    #[test]
    fn enable_and_disable_toggle_the_desired_state() {
        let mut issue = issue();
        issue.enable();
        assert!(issue.enabled);
        issue.disable();
        assert!(!issue.enabled);
    }
}
