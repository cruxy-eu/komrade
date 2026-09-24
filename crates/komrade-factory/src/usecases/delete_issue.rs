//! `delete_issue`: request an issue's deletion.
//!
//! The issue is removed at once when nobody has to clean up after it;
//! otherwise it stays, marked deleted, until its finalizers are removed (see
//! [`RemoveFinalizerCommand`](crate::RemoveFinalizerCommand)).

use exn::{OptionExt, ResultExt};
use komrade_issue::{DeleteOptions, IssueNumber, IssueRepository};

use crate::{Command, Event, HasClock, HasIssues, UseCaseEvent};

/// An issue was deleted: removed, or marked deleted until it is cleaned up.
#[derive(Debug, Clone, PartialEq)]
pub struct IssueDeletedEvent {
    pub number: IssueNumber,
    /// Whether the issue is gone, rather than waiting for its finalizers.
    pub removed: bool,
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
    /// The repository failed to read, save or remove the issue.
    #[error("failed to delete issue")]
    DeleteFailed,
}

/// Command: delete an issue.
#[derive(Debug, Clone)]
pub struct DeleteIssueCommand {
    pub number: IssueNumber,
    pub options: DeleteOptions,
}

impl<C: HasIssues + HasClock> Command<C> for DeleteIssueCommand {
    type Ok = IssueDeletedEvent;
    type Error = DeleteIssueError;

    async fn handle(self, cx: &C) -> exn::Result<IssueDeletedEvent, DeleteIssueError> {
        let issues = cx.issues();
        let mut issue = issues
            .get(&self.number)
            .await
            .or_raise(|| DeleteIssueError::DeleteFailed)?
            .ok_or_raise(|| DeleteIssueError::NotFound(self.number))?;
        issue.delete(cx.now(), self.options);
        let removed = issue.metadata.is_removable();
        if removed {
            issues.remove(&self.number).await
        } else {
            issues.save(issue).await
        }
        .or_raise(|| DeleteIssueError::DeleteFailed)?;
        Ok(IssueDeletedEvent {
            number: self.number,
            removed,
        })
    }
}

#[cfg(test)]
mod tests {
    use komrade_issue::finalizers;

    use super::*;
    use crate::test_support::{MockContext, TestApp};
    use crate::{AddFinalizerCommand, CreateIssueCommand, HasClock};

    async fn app_with_issue() -> (TestApp, MockContext) {
        let cx = MockContext::default();
        let app = TestApp::with_context(cx.clone());
        app.dispatch(CreateIssueCommand {
            title: "T".into(),
            description: "D".into(),
            phase: None,
        })
        .await
        .unwrap();
        (app, cx)
    }

    fn delete(options: DeleteOptions) -> DeleteIssueCommand {
        DeleteIssueCommand {
            number: IssueNumber::from(1),
            options,
        }
    }

    #[tokio::test]
    async fn an_issue_nobody_cleans_up_after_is_removed_at_once() {
        let (app, cx) = app_with_issue().await;

        let deleted = app
            .dispatch(delete(DeleteOptions::default()))
            .await
            .unwrap();

        assert!(deleted.removed);
        assert_eq!(
            app.published().last(),
            Some(&UseCaseEvent::IssueDeleted(deleted))
        );
        assert!(
            cx.issues()
                .get(&IssueNumber::from(1))
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn an_issue_with_a_finalizer_is_marked_deleted() {
        let (app, cx) = app_with_issue().await;
        app.dispatch(AddFinalizerCommand {
            number: IssueNumber::from(1),
            finalizer: finalizers::session(),
        })
        .await
        .unwrap();

        let deleted = app
            .dispatch(delete(DeleteOptions {
                remove_worktree: true,
            }))
            .await
            .unwrap();

        assert!(!deleted.removed);
        let stored = cx
            .issues()
            .get(&IssueNumber::from(1))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.metadata.deletion_timestamp, Some(cx.now()));
        assert_eq!(
            stored.metadata.finalizers,
            [finalizers::session(), finalizers::worktree()]
        );
    }

    #[tokio::test]
    async fn rejects_an_unknown_issue() {
        let app = TestApp::new();
        let err = app
            .dispatch(delete(DeleteOptions::default()))
            .await
            .unwrap_err();
        assert_eq!(*err, DeleteIssueError::NotFound(IssueNumber::from(1)));
        assert!(app.nothing_published());
    }
}
