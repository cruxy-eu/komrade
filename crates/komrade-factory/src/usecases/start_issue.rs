//! `start_issue`: start a piece of work — create an issue in the workflow's
//! entry phase, enabled, so the orchestrator picks it up.

use exn::{OptionExt, ResultExt};
use komrade_issue::IssueTitle;

use crate::usecases::create_issue::insert_issue;
use crate::{Command, HasCounters, HasIssues, HasWorkflow, IssueCreatedEvent};

/// Why starting work failed.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum StartIssueError {
    /// The title was empty or whitespace-only.
    #[error("title cannot be empty")]
    EmptyTitle,
    /// No workflow phase has an action, so there is nowhere to start work.
    #[error("the workflow has no phase that does anything")]
    NoEntryPhase,
    /// Numbering or saving the issue failed.
    #[error("failed to create issue")]
    CreateFailed,
}

/// Command: start work on something new.
#[derive(Debug, Clone)]
pub struct StartIssueCommand {
    pub title: String,
    pub description: String,
}

impl<C: HasIssues + HasCounters + HasWorkflow> Command<C> for StartIssueCommand {
    type Ok = IssueCreatedEvent;
    type Error = StartIssueError;

    async fn handle(self, cx: &C) -> exn::Result<IssueCreatedEvent, StartIssueError> {
        let title = IssueTitle::new(self.title).or_raise(|| StartIssueError::EmptyTitle)?;
        let workflow = cx.workflow();
        let entry = workflow
            .entry_phase()
            .ok_or_raise(|| StartIssueError::NoEntryPhase)?;
        insert_issue(cx, title, self.description, entry.id.clone(), true)
            .await
            .or_raise(|| StartIssueError::CreateFailed)
    }
}

#[cfg(test)]
mod tests {
    use komrade_issue::{IssueNumber, IssueRepository};
    use komrade_workflow::PhaseId;

    use super::*;
    use crate::UseCaseEvent;
    use crate::test_support::{MockContext, TestApp};

    #[tokio::test]
    async fn starts_an_enabled_issue_in_the_entry_phase() {
        let cx = MockContext::default();
        let app = TestApp::with_context(cx.clone());
        let started = app
            .dispatch(StartIssueCommand {
                title: "fix the login bug".into(),
                description: String::new(),
            })
            .await
            .unwrap();

        assert_eq!(started.phase, PhaseId::from("coding"));
        assert!(started.enabled);
        assert_eq!(app.published(), [UseCaseEvent::IssueCreated(started)]);
        let stored = cx
            .issues()
            .get(&IssueNumber::from(1))
            .await
            .unwrap()
            .unwrap();
        assert!(stored.enabled);
    }

    #[tokio::test]
    async fn rejects_empty_title() {
        let app = TestApp::new();
        let err = app
            .dispatch(StartIssueCommand {
                title: " ".into(),
                description: String::new(),
            })
            .await
            .unwrap_err();
        assert_eq!(*err, StartIssueError::EmptyTitle);
        assert!(app.nothing_published());
    }
}
