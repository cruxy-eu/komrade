//! Shared test scaffolding for usecase tests.
//!
//! Provides in-memory mock implementations of `Store`, `IssueRepository`,
//! `Counters`, and `Counter` so individual usecase test modules only contain
//! assertions.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use komrade_counter::{Counter, CounterError, Counters};
use komrade_issue::{Issue, IssueRepository, IssueRepositoryError};
use komrade_kernel::IssueNumber;
use komrade_workflow::Workflow;

use crate::Store;

#[derive(Clone, Default)]
pub(crate) struct MockRepo {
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
pub(crate) struct MemCounters {
    value: Arc<AtomicU64>,
}

pub(crate) struct MemCounter {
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
pub(crate) struct MockStore {
    pub(crate) issues: MockRepo,
    pub(crate) counters: MemCounters,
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
