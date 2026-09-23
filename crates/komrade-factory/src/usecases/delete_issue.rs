//! `delete_issue`: remove an issue from the board.

use exn::{ResultExt, bail};
use komrade_issue::{IssueNumber, IssueRepository, IssueRepositoryError};

use crate::{Command, Event, HasIssues, UseCaseEvent};

/// An issue was deleted.
#[derive(Debug, Clone, PartialEq)]
pub struct IssueDeletedEvent {
    pub number: IssueNumber,
}

impl Event for IssueDeletedEvent {}

impl From<IssueDeletedEvent> for UseCaseEvent {
    fn from(event: IssueDeletedEvent) -> Self {
        UseCaseEvent::IssueDeleted(event)
    }
}

/// Why deleting an issue failed.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum DeleteIssueError {
    /// No issue has this number.
    #[error("issue #{0} not found")]
    NotFound(IssueNumber),
    /// The repository failed to delete the issue.
    #[error("failed to delete issue")]
    DeleteFailed,
}

/// Command: delete an issue.
#[derive(Debug, Clone)]
pub struct DeleteIssueCommand {
    pub number: IssueNumber,
}

impl<C: HasIssues> Command<C> for DeleteIssueCommand {
    type Ok = IssueDeletedEvent;
    type Error = DeleteIssueError;

    async fn handle(self, cx: &C) -> exn::Result<IssueDeletedEvent, DeleteIssueError> {
        match cx.issues().remove(&self.number).await {
            Ok(()) => Ok(IssueDeletedEvent {
                number: self.number,
            }),
            Err(IssueRepositoryError::NotFound) => bail!(DeleteIssueError::NotFound(self.number)),
            Err(e) => Err(e).or_raise(|| DeleteIssueError::DeleteFailed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CreateIssueCommand;
    use crate::test_support::TestApp;

    #[tokio::test]
    async fn deletes_an_issue() {
        let app = TestApp::new();
        app.dispatch(CreateIssueCommand {
            title: "T".into(),
            description: "D".into(),
            phase: None,
        })
        .await
        .unwrap();

        let deleted = app
            .dispatch(DeleteIssueCommand {
                number: IssueNumber::from(1),
            })
            .await
            .unwrap();
        assert_eq!(
            app.published().last(),
            Some(&UseCaseEvent::IssueDeleted(deleted))
        );
    }
}
