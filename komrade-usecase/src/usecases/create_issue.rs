//! `create_issue`: create an issue in a workflow phase (defaulting to backlog).
//!
//! Spans two domains — it reads the workflow (from the context) to validate
//! the phase, then writes an issue. Landing in a phase can *trigger* actions
//! (auto_play); that is a downstream reactor on [`IssueCreatedEvent`], not this
//! command's concern.

use exn::{ResultExt, bail};
use komrade_issue::{Issue, IssueRepository, NextIssueNumber};
use komrade_kernel::{IssueNumber, IssueTitle, PhaseId};
use serde::Serialize;

use crate::{Command, Event, UseCaseContext};

/// An issue was created.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IssueCreatedEvent {
    pub number: IssueNumber,
    pub phase: PhaseId,
    pub title: IssueTitle,
    pub description: String,
}

impl Event for IssueCreatedEvent {
    const KIND: &'static str = "issue_created";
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

impl Command for CreateIssueCommand {
    type Ok = IssueCreatedEvent;
    type Error = CreateIssueError;

    async fn handle<C: UseCaseContext>(
        self,
        cx: &C,
    ) -> exn::Result<IssueCreatedEvent, CreateIssueError> {
        let title = IssueTitle::new(self.title).or_raise(|| CreateIssueError::EmptyTitle)?;
        let phase = self.phase.unwrap_or_else(|| PhaseId::from("backlog"));
        if cx.workflow().phase(&phase).is_none() {
            bail!(CreateIssueError::UnknownPhase(phase));
        }
        let number = IssueNumber::next(&cx.counters())
            .await
            .or_raise(|| CreateIssueError::NumberingFailed)?;
        let issue = Issue {
            number,
            phase: phase.clone(),
            title: title.clone(),
            description: self.description.clone(),
        };
        cx.issues()
            .save(issue)
            .await
            .or_raise(|| CreateIssueError::SaveFailed)?;
        Ok(IssueCreatedEvent {
            number,
            phase,
            title,
            description: self.description,
        })
    }
}

#[cfg(test)]
mod tests {
    use komrade_issue::{Issue, IssueRepository, IssueRepositoryError};
    use komrade_kernel::IssueNumber;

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
        };
        assert_eq!(created, expected);
        assert_eq!(app.published(), [expected]);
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

    #[tokio::test]
    async fn infra_failure_maps_to_save_failed() {
        // A repository whose `save` always fails — defined right here, so the
        // test owns its failure mode rather than a shared harness flag.
        #[derive(Clone)]
        struct FailingSaves;
        impl IssueRepository for FailingSaves {
            async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError> {
                Ok(Vec::new())
            }
            async fn get(
                &self,
                _number: &IssueNumber,
            ) -> Result<Option<Issue>, IssueRepositoryError> {
                Ok(None)
            }
            async fn save(&self, _issue: Issue) -> Result<(), IssueRepositoryError> {
                Err(IssueRepositoryError::Backend("save failed".into()))
            }
            async fn remove(&self, _number: &IssueNumber) -> Result<(), IssueRepositoryError> {
                Ok(())
            }
        }

        let app = TestApp::with_context(MockContext::with_repo(FailingSaves));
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
