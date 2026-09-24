//! Finalizers: whoever must clean up after an issue marks it, and unmarks it
//! once done. Removing the last finalizer of a deleted issue removes it.

use exn::{OptionExt, ResultExt};
use kibernetika_apimachinery::Finalizer;
use komrade_issue::{IssueNumber, IssueRepository};

use crate::{Command, Event, HasIssues, UseCaseEvent};

/// A finalizer was added to an issue.
#[derive(Debug, Clone, PartialEq)]
pub struct FinalizerAddedEvent {
    pub number: IssueNumber,
    pub finalizer: Finalizer,
}

impl Event for FinalizerAddedEvent {}

impl From<FinalizerAddedEvent> for UseCaseEvent {
    fn from(event: FinalizerAddedEvent) -> Self {
        UseCaseEvent::FinalizerAdded(event)
    }
}

/// A finalizer was removed from an issue.
#[derive(Debug, Clone, PartialEq)]
pub struct FinalizerRemovedEvent {
    pub number: IssueNumber,
    pub finalizer: Finalizer,
    /// Whether that removed the issue: it was deleted and this was its last
    /// finalizer.
    pub removed: bool,
}

impl Event for FinalizerRemovedEvent {}

impl From<FinalizerRemovedEvent> for UseCaseEvent {
    fn from(event: FinalizerRemovedEvent) -> Self {
        UseCaseEvent::FinalizerRemoved(event)
    }
}

/// Why adding or removing a finalizer failed.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum FinalizerError {
    /// No issue has this number.
    #[error("issue #{0} not found")]
    NotFound(IssueNumber),
    /// The repository failed to read, save or remove the issue.
    #[error("failed to save issue")]
    SaveFailed,
}

/// Command: add `finalizer` to an issue.
#[derive(Debug, Clone)]
pub struct AddFinalizerCommand {
    pub number: IssueNumber,
    pub finalizer: Finalizer,
}

impl<C: HasIssues> Command<C> for AddFinalizerCommand {
    type Ok = FinalizerAddedEvent;
    type Error = FinalizerError;

    async fn handle(self, cx: &C) -> exn::Result<FinalizerAddedEvent, FinalizerError> {
        let issues = cx.issues();
        let mut issue = issues
            .get(&self.number)
            .await
            .or_raise(|| FinalizerError::SaveFailed)?
            .ok_or_raise(|| FinalizerError::NotFound(self.number))?;
        issue.metadata.add_finalizer(self.finalizer.clone());
        issues
            .save(issue)
            .await
            .or_raise(|| FinalizerError::SaveFailed)?;
        Ok(FinalizerAddedEvent {
            number: self.number,
            finalizer: self.finalizer,
        })
    }
}

/// Command: remove `finalizer` from an issue, removing the issue if it was
/// deleted and nobody else has to clean up.
#[derive(Debug, Clone)]
pub struct RemoveFinalizerCommand {
    pub number: IssueNumber,
    pub finalizer: Finalizer,
}

impl<C: HasIssues> Command<C> for RemoveFinalizerCommand {
    type Ok = FinalizerRemovedEvent;
    type Error = FinalizerError;

    async fn handle(self, cx: &C) -> exn::Result<FinalizerRemovedEvent, FinalizerError> {
        let issues = cx.issues();
        let mut issue = issues
            .get(&self.number)
            .await
            .or_raise(|| FinalizerError::SaveFailed)?
            .ok_or_raise(|| FinalizerError::NotFound(self.number))?;
        issue.metadata.remove_finalizer(&self.finalizer);
        let removed = issue.metadata.is_removable();
        if removed {
            issues.remove(&self.number).await
        } else {
            issues.save(issue).await
        }
        .or_raise(|| FinalizerError::SaveFailed)?;
        Ok(FinalizerRemovedEvent {
            number: self.number,
            finalizer: self.finalizer,
            removed,
        })
    }
}

#[cfg(test)]
mod tests {
    use komrade_issue::{DeleteOptions, finalizers};

    use super::*;
    use crate::test_support::{MockContext, TestApp};
    use crate::{CreateIssueCommand, DeleteIssueCommand};

    const ONE: u64 = 1;

    async fn app_with_finalized_issue() -> (TestApp, MockContext) {
        let cx = MockContext::default();
        let app = TestApp::with_context(cx.clone());
        app.dispatch(CreateIssueCommand {
            title: "T".into(),
            description: "D".into(),
            phase: None,
        })
        .await
        .unwrap();
        app.dispatch(AddFinalizerCommand {
            number: IssueNumber::from(ONE),
            finalizer: finalizers::session(),
        })
        .await
        .unwrap();
        (app, cx)
    }

    fn remove_session() -> RemoveFinalizerCommand {
        RemoveFinalizerCommand {
            number: IssueNumber::from(ONE),
            finalizer: finalizers::session(),
        }
    }

    #[tokio::test]
    async fn removing_the_last_finalizer_of_a_deleted_issue_removes_it() {
        let (app, cx) = app_with_finalized_issue().await;
        app.dispatch(DeleteIssueCommand {
            number: IssueNumber::from(ONE),
            options: DeleteOptions::default(),
        })
        .await
        .unwrap();

        let removed = app.dispatch(remove_session()).await.unwrap();

        assert!(removed.removed);
        assert!(
            cx.issues()
                .get(&IssueNumber::from(ONE))
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn removing_a_finalizer_of_a_live_issue_keeps_it() {
        let (app, cx) = app_with_finalized_issue().await;

        let removed = app.dispatch(remove_session()).await.unwrap();

        assert!(!removed.removed);
        let stored = cx
            .issues()
            .get(&IssueNumber::from(ONE))
            .await
            .unwrap()
            .unwrap();
        assert!(stored.metadata.finalizers.is_empty());
    }
}
