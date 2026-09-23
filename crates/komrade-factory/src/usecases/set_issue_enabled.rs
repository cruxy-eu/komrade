//! `set_issue_enabled`: enable or disable an issue in its current phase.

use exn::{OptionExt, ResultExt};
use komrade_issue::{IssueNumber, IssueRepository};

use crate::{Command, Event, HasIssues, UseCaseEvent};

/// An issue was enabled or disabled.
#[derive(Debug, Clone, PartialEq)]
pub struct IssueEnabledChangedEvent {
    pub number: IssueNumber,
    pub enabled: bool,
}

impl Event for IssueEnabledChangedEvent {}

impl From<IssueEnabledChangedEvent> for UseCaseEvent {
    fn from(event: IssueEnabledChangedEvent) -> Self {
        UseCaseEvent::IssueEnabledChanged(event)
    }
}

/// Why enabling or disabling an issue failed.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum SetIssueEnabledError {
    /// No issue has this number.
    #[error("issue #{0} not found")]
    NotFound(IssueNumber),
    /// The repository failed to read or write the issue.
    #[error("failed to save issue")]
    SaveFailed,
}

/// Command: enable (`enabled: true`) or disable (`enabled: false`) an issue.
#[derive(Debug, Clone)]
pub struct SetIssueEnabledCommand {
    pub number: IssueNumber,
    pub enabled: bool,
}

impl<C: HasIssues> Command<C> for SetIssueEnabledCommand {
    type Ok = IssueEnabledChangedEvent;
    type Error = SetIssueEnabledError;

    async fn handle(self, cx: &C) -> exn::Result<IssueEnabledChangedEvent, SetIssueEnabledError> {
        let issues = cx.issues();
        let mut issue = issues
            .get(&self.number)
            .await
            .or_raise(|| SetIssueEnabledError::SaveFailed)?
            .ok_or_raise(|| SetIssueEnabledError::NotFound(self.number))?;
        if self.enabled {
            issue.enable();
        } else {
            issue.disable();
        }
        issues
            .save(issue)
            .await
            .or_raise(|| SetIssueEnabledError::SaveFailed)?;
        Ok(IssueEnabledChangedEvent {
            number: self.number,
            enabled: self.enabled,
        })
    }
}

#[cfg(test)]
mod tests {
    use komrade_issue::IssueRepository;

    use super::*;
    use crate::CreateIssueCommand;
    use crate::test_support::{MockContext, TestApp};

    #[tokio::test]
    async fn enables_and_disables_an_issue() {
        let cx = MockContext::default();
        let app = TestApp::with_context(cx.clone());
        app.dispatch(CreateIssueCommand {
            title: "T".into(),
            description: "D".into(),
            phase: None,
        })
        .await
        .unwrap();

        let enabled = app
            .dispatch(SetIssueEnabledCommand {
                number: IssueNumber::from(1),
                enabled: true,
            })
            .await
            .unwrap();
        assert!(enabled.enabled);
        let stored = cx
            .issues()
            .get(&IssueNumber::from(1))
            .await
            .unwrap()
            .unwrap();
        assert!(stored.enabled);

        app.dispatch(SetIssueEnabledCommand {
            number: IssueNumber::from(1),
            enabled: false,
        })
        .await
        .unwrap();
        let stored = cx
            .issues()
            .get(&IssueNumber::from(1))
            .await
            .unwrap()
            .unwrap();
        assert!(!stored.enabled);
    }

    #[tokio::test]
    async fn rejects_an_unknown_issue() {
        let app = TestApp::new();
        let err = app
            .dispatch(SetIssueEnabledCommand {
                number: IssueNumber::from(9),
                enabled: true,
            })
            .await
            .unwrap_err();
        assert_eq!(*err, SetIssueEnabledError::NotFound(IssueNumber::from(9)));
        assert!(app.nothing_published());
    }
}
