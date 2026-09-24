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

use chrono::{DateTime, Utc};
use kibernetika_apimachinery::{ObjectMeta, Resource};
use komrade_workflow::{Phase, PhaseId};

/// A single issue: a numbered unit of work in a workflow phase.
///
/// The [`number`](Issue::number) is the identity — issues are referred to by it
/// (`#42`), so there is no separate opaque id.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub number: IssueNumber,
    /// Which workflow phase the issue sits in.
    pub phase: PhaseId,
    pub title: IssueTitle,
    /// Free text; a future agent session's prompt draws from this.
    pub description: String,
    /// Whether the issue should be worked on in its phase: the desired state
    /// the orchestrator acts on (start the phase's action, or stop it).
    pub enabled: bool,
    pub metadata: ObjectMeta,
}

impl Resource for Issue {
    fn metadata(&self) -> &ObjectMeta {
        &self.metadata
    }

    fn metadata_mut(&mut self) -> &mut ObjectMeta {
        &mut self.metadata
    }
}

/// The finalizers an issue can carry: what must be cleaned up before it is
/// removed.
pub mod finalizers {
    use kibernetika_apimachinery::Finalizer;

    /// Its session is released; added before a session is started for it.
    pub fn session() -> Finalizer {
        Finalizer::new("komrade.io/session")
    }

    /// Its worktree and branch are removed; added by
    /// [`Issue::delete`](crate::Issue::delete) on request.
    pub fn worktree() -> Finalizer {
        Finalizer::new("komrade.io/worktree")
    }
}

/// What deleting an issue cleans up besides the issue: one field per kind of
/// work, so new kinds are new fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeleteOptions {
    /// Remove the issue's worktree and branch, unless they hold uncommitted
    /// or unpushed work; otherwise they are kept, as a plain session.
    pub remove_worktree: bool,
}

impl Issue {
    /// A new issue in `phase`: no description, disabled, fresh metadata.
    pub fn new(number: IssueNumber, phase: PhaseId, title: IssueTitle) -> Self {
        Self {
            number,
            phase,
            title,
            description: String::new(),
            enabled: false,
            metadata: ObjectMeta::default(),
        }
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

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

    /// Stop the issue and request its deletion `at`. It is removed once its
    /// finalizers are gone; removing the worktree is one more finalizer, and
    /// only needed while a session exists to clean up.
    pub fn delete(&mut self, at: DateTime<Utc>, options: DeleteOptions) {
        self.enabled = false;
        if options.remove_worktree && self.metadata.has_finalizer(&finalizers::session()) {
            self.metadata.add_finalizer(finalizers::worktree());
        }
        self.metadata.delete(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_workflow::Workflow;

    fn issue() -> Issue {
        Issue::new(
            IssueNumber::from(1),
            PhaseId::new("backlog"),
            IssueTitle::new("Add dark mode").unwrap(),
        )
        .description("Respect the system preference.")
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

    fn at() -> DateTime<Utc> {
        DateTime::from_timestamp(1, 0).unwrap()
    }

    const REMOVE_WORKTREE: DeleteOptions = DeleteOptions {
        remove_worktree: true,
    };

    #[test]
    fn deleting_stops_the_issue_and_records_the_request() {
        let mut issue = issue().enabled(true);

        issue.delete(at(), DeleteOptions::default());

        assert!(!issue.enabled);
        assert_eq!(issue.metadata.deletion_timestamp, Some(at()));
        assert!(issue.metadata.is_removable());
    }

    #[test]
    fn removing_the_worktree_waits_for_its_cleanup() {
        let mut issue = issue();
        issue.metadata.add_finalizer(finalizers::session());

        issue.delete(at(), REMOVE_WORKTREE);

        assert_eq!(
            issue.metadata.finalizers,
            [finalizers::session(), finalizers::worktree()]
        );
    }

    #[test]
    fn without_a_session_there_is_no_worktree_to_remove() {
        let mut issue = issue();

        issue.delete(at(), REMOVE_WORKTREE);

        assert!(issue.metadata.is_removable());
    }

    #[test]
    fn an_issue_is_a_resource() {
        let mut issue = issue();
        issue.metadata_mut().add_finalizer(finalizers::session());
        assert!(issue.metadata().has_finalizer(&finalizers::session()));
    }
}
