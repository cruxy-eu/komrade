//! `create_issue`: create an issue in a workflow phase (defaulting to backlog).
//!
//! Spans two domains — it reads the workflow (from the context) to validate
//! the phase, then writes an issue. Landing in a phase can *trigger* actions
//! (auto_play); that is a downstream reactor on [`IssueCreatedEvent`], not this
//! command's concern.

use komrade_issue::{Issue, IssueRepository, NextIssueNumber};
use komrade_kernel::{IssueNumber, IssueTitle, PhaseId};
use serde::Serialize;

use crate::{Event, UseCaseContext};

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
pub enum CreateIssueFailed {
    /// The title was empty or whitespace-only.
    #[error("title cannot be empty")]
    EmptyTitle,
    /// The requested phase is not part of the workflow.
    #[error("unknown phase: {0}")]
    UnknownPhase(PhaseId),
    /// A backend (counter or repository) rejected the write.
    #[error("issue store error: {0}")]
    Store(String),
}

/// Create an issue in `phase` (defaulting to `backlog`).
pub(crate) async fn create_issue(
    cx: &impl UseCaseContext,
    title: String,
    description: String,
    phase: Option<PhaseId>,
) -> Result<IssueCreatedEvent, CreateIssueFailed> {
    let title = IssueTitle::new(title).map_err(|_| CreateIssueFailed::EmptyTitle)?;
    let phase = phase.unwrap_or_else(|| PhaseId::from("backlog"));
    if cx.workflow().phase(&phase).is_none() {
        return Err(CreateIssueFailed::UnknownPhase(phase));
    }
    let counters = cx.counters();
    let number = IssueNumber::next(&counters)
        .await
        .map_err(|e| CreateIssueFailed::Store(e.to_string()))?;
    let issue = Issue {
        number,
        phase,
        title: title.clone(),
        description,
    };
    let created = IssueCreatedEvent {
        number: issue.number,
        phase: issue.phase.clone(),
        title,
        description: issue.description.clone(),
    };
    cx.issues()
        .save(issue)
        .await
        .map_err(|e| CreateIssueFailed::Store(e.to_string()))?;
    Ok(created)
}

/// `create_issue` as a dispatchable [`Command`](crate::Command).
pub struct CreateIssueCommand {
    pub title: String,
    pub description: String,
    pub phase: Option<PhaseId>,
}

impl crate::Command for CreateIssueCommand {
    type Ok = IssueCreatedEvent;
    type Err = CreateIssueFailed;

    #[allow(clippy::manual_async_fn)]
    fn handle<C: crate::UseCaseContext>(
        self,
        cx: &C,
    ) -> impl std::future::Future<Output = Result<IssueCreatedEvent, CreateIssueFailed>> + Send
    {
        create_issue(cx, self.title, self.description, self.phase)
    }
}

#[cfg(test)]
mod tests {
    use komrade_kernel::IssueNumber;

    use super::*;
    use crate::Dispatcher;
    use crate::test_support::{MockContext, RecordingSink};

    #[tokio::test]
    async fn dispatch_creates_issue_and_publishes() {
        let sink = RecordingSink::default();
        let dispatcher = Dispatcher::new(MockContext::default(), sink.clone());
        let created = dispatcher
            .dispatch(CreateIssueCommand {
                title: "T".into(),
                description: "D".into(),
                phase: None,
            })
            .await
            .unwrap();
        assert_eq!(created.phase, PhaseId::from("backlog"));
        assert_eq!(created.number, IssueNumber::from(1));
        assert_eq!(created.title, IssueTitle::new("T").unwrap());
        assert_eq!(created.description, "D");
        assert_eq!(sink.published.lock().unwrap().as_slice(), ["issue_created"]);
    }

    #[tokio::test]
    async fn rejects_empty_title() {
        let sink = RecordingSink::default();
        let dispatcher = Dispatcher::new(MockContext::default(), sink.clone());
        let err = dispatcher
            .dispatch(CreateIssueCommand {
                title: "   ".into(),
                description: "d".into(),
                phase: None,
            })
            .await
            .unwrap_err();
        assert_eq!(err, CreateIssueFailed::EmptyTitle);
        assert!(sink.published.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn rejects_unknown_phase() {
        let sink = RecordingSink::default();
        let dispatcher = Dispatcher::new(MockContext::default(), sink.clone());
        let err = dispatcher
            .dispatch(CreateIssueCommand {
                title: "T".into(),
                description: "D".into(),
                phase: Some(PhaseId::from("nope")),
            })
            .await
            .unwrap_err();
        assert_eq!(err, CreateIssueFailed::UnknownPhase(PhaseId::from("nope")));
        assert!(sink.published.lock().unwrap().is_empty());
    }
}
