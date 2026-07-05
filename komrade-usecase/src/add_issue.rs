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
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    use komrade_counter::{Counter, CounterError, Counters};
    use komrade_issue::{Issue, IssueRepository, IssueRepositoryError};
    use komrade_workflow::Workflow;

    use super::*;

    #[derive(Clone, Default)]
    struct MockRepo {
        issues: Arc<Mutex<Vec<Issue>>>,
    }
    impl IssueRepository for MockRepo {
        async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError> {
            Ok(self.issues.lock().unwrap().clone())
        }
        async fn get(&self, number: &IssueNumber) -> Result<Option<Issue>, IssueRepositoryError> {
            Ok(self
                .issues
                .lock()
                .unwrap()
                .iter()
                .find(|i| &i.number == number)
                .cloned())
        }
        async fn save(&self, issue: Issue) -> Result<(), IssueRepositoryError> {
            let mut all = self.issues.lock().unwrap();
            all.retain(|i| i.number != issue.number);
            all.push(issue);
            Ok(())
        }
        async fn remove(&self, number: &IssueNumber) -> Result<(), IssueRepositoryError> {
            self.issues.lock().unwrap().retain(|i| &i.number != number);
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct MemCounters {
        value: Arc<AtomicU64>,
    }
    struct MemCounter {
        value: Arc<AtomicU64>,
    }
    impl Counters for MemCounters {
        type Counter = MemCounter;
        fn get(&self, _name: &str) -> MemCounter {
            MemCounter {
                value: self.value.clone(),
            }
        }
    }
    impl Counter for MemCounter {
        async fn next(&self) -> Result<u64, CounterError> {
            Ok(self.value.fetch_add(1, Ordering::Relaxed) + 1)
        }
    }

    #[derive(Clone, Default)]
    struct MockStore {
        issues: MockRepo,
        counters: MemCounters,
    }
    impl Store for MockStore {
        type Issues = MockRepo;
        type Counters = MemCounters;
        fn issues(&self) -> MockRepo {
            self.issues.clone()
        }
        fn counters(&self) -> MemCounters {
            self.counters.clone()
        }
        fn workflow(&self) -> Workflow {
            Workflow::default_workflow()
        }
    }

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
