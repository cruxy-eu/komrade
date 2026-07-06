//! `create_issue`: create an issue in a workflow phase (defaulting to backlog).
//!
//! Spans two domains — it reads the workflow (from the store) to validate the
//! phase, then writes an issue. Landing in a phase can *trigger* actions
//! (auto_play); that is a downstream reactor on [`IssueCreatedEvent`], not this
//! command's concern.

use komrade_issue::{Issue, IssueRepository, NextIssueNumber};
use komrade_kernel::{IssueNumber, IssueTitle, PhaseId};
use serde::Serialize;

use crate::{Event, FailureEvent, Store, command};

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
#[derive(Debug, PartialEq, Serialize, thiserror::Error)]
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

impl Event for CreateIssueFailed {
    const KIND: &'static str = "create_issue_failed";
}

impl FailureEvent for CreateIssueFailed {}

/// Create an issue in `phase` (defaulting to `backlog`).
#[command]
pub async fn create_issue<S: Store>(
    store: &S,
    title: String,
    description: String,
    phase: Option<PhaseId>,
) -> Result<IssueCreatedEvent, CreateIssueFailed> {
    let title = IssueTitle::new(title).map_err(|_| CreateIssueFailed::EmptyTitle)?;
    let phase = phase.unwrap_or_else(|| PhaseId::from("backlog"));
    if store.workflow().phase(&phase).is_none() {
        return Err(CreateIssueFailed::UnknownPhase(phase));
    }
    let counters = store.counters();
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
    store
        .issues()
        .save(issue)
        .await
        .map_err(|e| CreateIssueFailed::Store(e.to_string()))?;
    Ok(created)
}

#[cfg(test)]
mod tests {
    use komrade_kernel::IssueNumber;

    use super::*;
    use crate::test_support::MockStore;

    #[tokio::test]
    async fn defaults_to_backlog_and_assigns_number() {
        let store = MockStore::default();
        let created = create_issue(&store, "Title".into(), "Desc".into(), None)
            .await
            .unwrap();
        assert_eq!(created.phase, PhaseId::from("backlog"));
        assert_eq!(created.number, IssueNumber::from(1));
        assert_eq!(created.title, IssueTitle::new("Title").unwrap());
        assert_eq!(created.description, "Desc");
    }

    #[tokio::test]
    async fn rejects_unknown_phase() {
        let store = MockStore::default();
        let err = create_issue(&store, "T".into(), "D".into(), Some(PhaseId::from("nope")))
            .await
            .unwrap_err();
        assert_eq!(err, CreateIssueFailed::UnknownPhase(PhaseId::from("nope")));
    }

    #[tokio::test]
    async fn rejects_empty_title() {
        let store = MockStore::default();
        let err = create_issue(&store, "   ".into(), "d".into(), None)
            .await
            .unwrap_err();
        assert_eq!(err, CreateIssueFailed::EmptyTitle);
    }

    #[tokio::test]
    async fn assigns_increasing_numbers() {
        let store = MockStore::default();
        let a = create_issue(&store, "A".into(), String::new(), None)
            .await
            .unwrap();
        let b = create_issue(&store, "B".into(), String::new(), None)
            .await
            .unwrap();
        assert_eq!(a.number, IssueNumber::from(1));
        assert_eq!(b.number, IssueNumber::from(2));
    }
}
