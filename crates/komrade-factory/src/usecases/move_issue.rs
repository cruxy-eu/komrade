//! `move_issue`: move an issue into another workflow phase.
//!
//! Entering the phase decides whether the issue is enabled there (see
//! [`Issue::enter`](komrade_issue::Issue::enter)).

use exn::{OptionExt, ResultExt, bail};
use komrade_issue::{IssueNumber, IssueRepository};
use komrade_workflow::PhaseId;

use crate::{Command, Event, HasIssues, HasWorkflow, UseCaseEvent};

/// An issue moved into a phase.
#[derive(Debug, Clone, PartialEq)]
pub struct IssueMovedEvent {
    pub number: IssueNumber,
    pub phase: PhaseId,
    pub enabled: bool,
}

impl Event for IssueMovedEvent {}

impl From<IssueMovedEvent> for UseCaseEvent {
    fn from(event: IssueMovedEvent) -> Self {
        UseCaseEvent::IssueMoved(event)
    }
}

/// Why moving an issue failed.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum MoveIssueError {
    /// No issue has this number.
    #[error("issue #{0} not found")]
    NotFound(IssueNumber),
    /// The target phase is not part of the workflow.
    #[error("unknown phase: {0}")]
    UnknownPhase(PhaseId),
    /// The repository failed to read or write the issue.
    #[error("failed to save issue")]
    SaveFailed,
}

/// Command: move an issue into another workflow phase.
#[derive(Debug, Clone)]
pub struct MoveIssueCommand {
    pub number: IssueNumber,
    pub phase: PhaseId,
}

impl<C: HasIssues + HasWorkflow> Command<C> for MoveIssueCommand {
    type Ok = IssueMovedEvent;
    type Error = MoveIssueError;

    async fn handle(self, cx: &C) -> exn::Result<IssueMovedEvent, MoveIssueError> {
        let workflow = cx.workflow();
        let Some(phase) = workflow.phase(&self.phase) else {
            bail!(MoveIssueError::UnknownPhase(self.phase));
        };
        let issues = cx.issues();
        let mut issue = issues
            .get(&self.number)
            .await
            .or_raise(|| MoveIssueError::SaveFailed)?
            .ok_or_raise(|| MoveIssueError::NotFound(self.number))?;
        issue.enter(phase);
        let event = IssueMovedEvent {
            number: issue.number,
            phase: issue.phase.clone(),
            enabled: issue.enabled,
        };
        issues
            .save(issue)
            .await
            .or_raise(|| MoveIssueError::SaveFailed)?;
        Ok(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CreateIssueCommand;
    use crate::test_support::TestApp;

    async fn app_with_issue() -> TestApp {
        let app = TestApp::new();
        app.dispatch(CreateIssueCommand {
            title: "T".into(),
            description: "D".into(),
            phase: None,
        })
        .await
        .unwrap();
        app
    }

    #[tokio::test]
    async fn moving_into_an_auto_play_phase_plays_the_issue() {
        let app = app_with_issue().await;
        let moved = app
            .dispatch(MoveIssueCommand {
                number: IssueNumber::from(1),
                phase: PhaseId::from("coding"),
            })
            .await
            .unwrap();
        let expected = IssueMovedEvent {
            number: IssueNumber::from(1),
            phase: PhaseId::from("coding"),
            enabled: true,
        };
        assert_eq!(moved, expected);
        assert_eq!(
            app.published().last(),
            Some(&UseCaseEvent::IssueMoved(expected))
        );
    }

    #[tokio::test]
    async fn rejects_an_unknown_issue() {
        let app = TestApp::new();
        let err = app
            .dispatch(MoveIssueCommand {
                number: IssueNumber::from(9),
                phase: PhaseId::from("coding"),
            })
            .await
            .unwrap_err();
        assert_eq!(*err, MoveIssueError::NotFound(IssueNumber::from(9)));
        assert!(app.nothing_published());
    }

    #[tokio::test]
    async fn rejects_an_unknown_phase() {
        let app = app_with_issue().await;
        let err = app
            .dispatch(MoveIssueCommand {
                number: IssueNumber::from(1),
                phase: PhaseId::from("nope"),
            })
            .await
            .unwrap_err();
        assert_eq!(*err, MoveIssueError::UnknownPhase(PhaseId::from("nope")));
    }
}
