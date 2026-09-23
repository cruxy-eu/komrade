//! `create_issue`: create an issue in a workflow phase (defaulting to backlog).
//!
//! Spans two domains — it reads the workflow (from the context) to validate
//! the phase, then writes an issue. Landing in an auto-play phase enables the
//! issue as enabled; acting on that is the orchestrator's job, not this command's.

use exn::{ResultExt, bail};
use komrade_issue::{Issue, IssueRepository, NextIssueNumber};
use komrade_issue::{IssueNumber, IssueTitle};
use komrade_workflow::PhaseId;

use crate::{Command, Event, HasCounters, HasIssues, HasWorkflow, UseCaseEvent};

/// An issue was created.
#[derive(Debug, Clone, PartialEq)]
pub struct IssueCreatedEvent {
    pub number: IssueNumber,
    pub phase: PhaseId,
    pub title: IssueTitle,
    pub description: String,
    pub enabled: bool,
}

impl Event for IssueCreatedEvent {}

impl From<IssueCreatedEvent> for UseCaseEvent {
    fn from(event: IssueCreatedEvent) -> Self {
        UseCaseEvent::IssueCreated(event)
    }
}

/// Why creating an issue failed.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum CreateIssueError {
    /// The title was empty or whitespace-only.
    #[error("title cannot be empty")]
    EmptyTitle,
    /// The requested phase is not part of the workflow.
    #[error("unknown phase: {0}")]
    UnknownPhase(PhaseId),
    /// Failed to mint the next issue number.
    #[error("failed to allocate issue number")]
    NumberingFailed,
    /// The repository rejected the write.
    #[error("failed to save issue")]
    SaveFailed,
}

/// Command: create an issue in a workflow phase (defaulting to backlog).
#[derive(Debug, Clone)]
pub struct CreateIssueCommand {
    pub title: String,
    pub description: String,
    pub phase: Option<PhaseId>,
}

impl<C: HasIssues + HasCounters + HasWorkflow> Command<C> for CreateIssueCommand {
    type Ok = IssueCreatedEvent;
    type Error = CreateIssueError;

    async fn handle(self, cx: &C) -> exn::Result<IssueCreatedEvent, CreateIssueError> {
        let title = IssueTitle::new(self.title).or_raise(|| CreateIssueError::EmptyTitle)?;
        let phase = self.phase.unwrap_or_else(|| PhaseId::from("backlog"));
        let workflow = cx.workflow();
        let Some(entered) = workflow.phase(&phase) else {
            bail!(CreateIssueError::UnknownPhase(phase));
        };
        let enabled = entered.auto_play;
        insert_issue(cx, title, self.description, phase, enabled).await
    }
}

/// Mint a number for a new issue and save it, returning the created event.
/// Shared by the commands that create issues.
pub(crate) async fn insert_issue<C: HasIssues + HasCounters>(
    cx: &C,
    title: IssueTitle,
    description: String,
    phase: PhaseId,
    enabled: bool,
) -> exn::Result<IssueCreatedEvent, CreateIssueError> {
    // The number is minted before the save, on a separate connection: a
    // failed save leaves a gap in the sequence. Acceptable — issue numbers
    // are identifiers, not a gapless ledger.
    let number = IssueNumber::next(&cx.counters())
        .await
        .or_raise(|| CreateIssueError::NumberingFailed)?;
    let issue = Issue {
        number,
        phase: phase.clone(),
        title: title.clone(),
        description: description.clone(),
        enabled,
    };
    cx.issues()
        .save(issue)
        .await
        .or_raise(|| CreateIssueError::SaveFailed)?;
    Ok(IssueCreatedEvent {
        number,
        phase,
        title,
        description,
        enabled,
    })
}

#[cfg(test)]
mod tests {
    use komrade_issue::IssueNumber;
    use komrade_issue::IssueRepositoryError;

    use super::*;
    use crate::test_support::{MockContext, TestApp};

    #[tokio::test]
    async fn creates_issue_and_publishes_the_event() {
        let app = TestApp::new();
        let created = app
            .dispatch(CreateIssueCommand {
                title: "T".into(),
                description: "D".into(),
                phase: None,
            })
            .await
            .unwrap();
        let expected = IssueCreatedEvent {
            number: IssueNumber::from(1),
            phase: PhaseId::from("backlog"),
            title: IssueTitle::new("T").unwrap(),
            description: "D".into(),
            enabled: false,
        };
        assert_eq!(created, expected);
        assert_eq!(app.published(), [UseCaseEvent::IssueCreated(expected)]);
    }

    #[tokio::test]
    async fn creating_in_an_auto_play_phase_enables_the_issue() {
        let app = TestApp::new();
        let created = app
            .dispatch(CreateIssueCommand {
                title: "T".into(),
                description: "D".into(),
                phase: Some(PhaseId::from("coding")),
            })
            .await
            .unwrap();
        assert!(created.enabled);
    }

    #[tokio::test]
    async fn rejects_empty_title() {
        let app = TestApp::new();
        let err = app
            .dispatch(CreateIssueCommand {
                title: "   ".into(),
                description: "d".into(),
                phase: None,
            })
            .await
            .unwrap_err();
        assert_eq!(*err, CreateIssueError::EmptyTitle);
        assert!(app.nothing_published());
    }

    #[tokio::test]
    async fn rejects_unknown_phase() {
        let app = TestApp::new();
        let err = app
            .dispatch(CreateIssueCommand {
                title: "T".into(),
                description: "D".into(),
                phase: Some(PhaseId::from("nope")),
            })
            .await
            .unwrap_err();
        assert_eq!(*err, CreateIssueError::UnknownPhase(PhaseId::from("nope")));
        assert!(app.nothing_published());
    }

    /// A repository whose `save` always fails; everything else succeeds empty.
    #[derive(Clone)]
    struct FailingSaveIssues;

    impl IssueRepository for FailingSaveIssues {
        async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError> {
            Ok(Vec::new())
        }

        async fn get(&self, _: &IssueNumber) -> Result<Option<Issue>, IssueRepositoryError> {
            Ok(None)
        }

        async fn save(&self, _: Issue) -> Result<(), IssueRepositoryError> {
            Err(IssueRepositoryError::Backend("save failed".into()))
        }

        async fn remove(&self, _: &IssueNumber) -> Result<(), IssueRepositoryError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn reports_a_save_error_as_save_failed() {
        let app = TestApp::with_context(MockContext::default().set_issues(FailingSaveIssues));
        let err = app
            .dispatch(CreateIssueCommand {
                title: "T".into(),
                description: "D".into(),
                phase: None,
            })
            .await
            .unwrap_err();
        assert_eq!(*err, CreateIssueError::SaveFailed);
        assert!(app.nothing_published());
    }
}
