//! `add_issue`: create an issue in a workflow phase (defaulting to backlog).
//!
//! Spans two domains — it reads the workflow (from the store) to validate the
//! phase, then writes an issue. Landing in a phase can *trigger* actions
//! (auto_play); that is a downstream reactor on [`IssueAdded`], not this
//! command's concern.

use komrade_issue::{Issue, IssueRepository, next_issue_number};
use komrade_kernel::{IssueNumber, PhaseId};
use serde::Serialize;

use crate::{Event, FailureEvent, Store, command};

/// An issue was created.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IssueAdded {
    pub number: IssueNumber,
    pub phase: PhaseId,
    pub title: String,
    pub description: String,
}

impl Event for IssueAdded {
    const KIND: &'static str = "issue_added";
}

/// Why adding an issue failed.
#[derive(Debug, PartialEq, Serialize, thiserror::Error)]
pub enum AddIssueFailed {
    /// The requested phase is not part of the workflow.
    #[error("unknown phase: {0}")]
    UnknownPhase(PhaseId),
    /// A backend (counter or repository) rejected the write.
    #[error("issue store error: {0}")]
    Store(String),
}

impl Event for AddIssueFailed {
    const KIND: &'static str = "add_issue_failed";
}

impl FailureEvent for AddIssueFailed {}

/// Create an issue in `phase` (defaulting to `backlog`).
#[command]
pub async fn add_issue<S: Store>(
    store: &S,
    title: String,
    description: String,
    phase: Option<PhaseId>,
) -> Result<IssueAdded, AddIssueFailed> {
    let phase = phase.unwrap_or_else(|| PhaseId::from("backlog"));
    if store.workflow().phase(&phase).is_none() {
        return Err(AddIssueFailed::UnknownPhase(phase));
    }
    let counters = store.counters();
    let number = next_issue_number(&counters)
        .await
        .map_err(|e| AddIssueFailed::Store(e.to_string()))?;
    let issue = Issue {
        number,
        phase,
        title,
        description,
    };
    let added = IssueAdded {
        number: issue.number,
        phase: issue.phase.clone(),
        title: issue.title.clone(),
        description: issue.description.clone(),
    };
    store
        .issues()
        .save(issue)
        .await
        .map_err(|e| AddIssueFailed::Store(e.to_string()))?;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use komrade_kernel::IssueNumber;

    use super::*;
    use crate::test_support::MockStore;

    #[tokio::test]
    async fn defaults_to_backlog_and_assigns_number() {
        let store = MockStore::default();
        let added = add_issue(&store, "Title".into(), "Desc".into(), None)
            .await
            .unwrap();
        assert_eq!(added.phase, PhaseId::from("backlog"));
        assert_eq!(added.number, IssueNumber::from(1));
        assert_eq!(added.title, "Title");
        assert_eq!(added.description, "Desc");
    }

    #[tokio::test]
    async fn rejects_unknown_phase() {
        let store = MockStore::default();
        let err = add_issue(&store, "T".into(), "D".into(), Some(PhaseId::from("nope")))
            .await
            .unwrap_err();
        assert_eq!(err, AddIssueFailed::UnknownPhase(PhaseId::from("nope")));
    }

    #[tokio::test]
    async fn assigns_increasing_numbers() {
        let store = MockStore::default();
        let a = add_issue(&store, "A".into(), String::new(), None)
            .await
            .unwrap();
        let b = add_issue(&store, "B".into(), String::new(), None)
            .await
            .unwrap();
        assert_eq!(a.number, IssueNumber::from(1));
        assert_eq!(b.number, IssueNumber::from(2));
    }
}
