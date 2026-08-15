//! Shared test scaffolding for usecase tests.
//!
//! Provides in-memory mock implementations of `UseCaseContext`,
//! `IssueRepository`, `Counters`, `Counter`, and `EventSink` so individual
//! usecase test modules only contain assertions.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use komrade_counter::{Counter, CounterError, Counters};
use komrade_issue::{Issue, IssueRepository, IssueRepositoryError};
use komrade_kernel::IssueNumber;
use komrade_workflow::Workflow;

use crate::UseCaseContext;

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
pub(crate) struct MockContext {
    pub(crate) issues: MockRepo,
    pub(crate) counters: MemCounters,
}

impl UseCaseContext for MockContext {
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

/// An `IssueRepository` whose `save` always fails, for exercising the infra
/// error channel.
#[derive(Clone, Default)]
pub(crate) struct FailingRepo;

impl IssueRepository for FailingRepo {
    async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError> {
        Ok(Vec::new())
    }

    async fn get(&self, _number: &IssueNumber) -> Result<Option<Issue>, IssueRepositoryError> {
        Ok(None)
    }

    async fn save(&self, _issue: Issue) -> Result<(), IssueRepositoryError> {
        Err(IssueRepositoryError::Backend("boom".into()))
    }

    async fn remove(&self, _number: &IssueNumber) -> Result<(), IssueRepositoryError> {
        Ok(())
    }
}

/// A context whose issue repository always fails to save, for testing the
/// infra error channel of commands.
#[derive(Clone, Default)]
pub(crate) struct FailingContext {
    pub(crate) issues: FailingRepo,
    pub(crate) counters: MemCounters,
}

impl UseCaseContext for FailingContext {
    type Issues = FailingRepo;
    type Counters = MemCounters;

    fn issues(&self) -> FailingRepo {
        self.issues.clone()
    }

    fn counters(&self) -> MemCounters {
        self.counters.clone()
    }

    fn workflow(&self) -> Workflow {
        Workflow::default_workflow()
    }
}

/// A test [`EventSink`](crate::EventSink) that records what was published, so
/// tests can assert on it without reaching into its internals.
#[derive(Clone, Default)]
pub(crate) struct MockEventBus {
    published: Arc<Mutex<Vec<String>>>,
}

impl MockEventBus {
    /// The `KIND`s of the events published so far, in order.
    pub(crate) fn published(&self) -> Vec<String> {
        self.published.lock().unwrap().clone()
    }

    /// Whether nothing has been published.
    pub(crate) fn nothing_published(&self) -> bool {
        self.published.lock().unwrap().is_empty()
    }
}

impl crate::EventSink for MockEventBus {
    fn publish<E: crate::Event>(&self, _event: &E) {
        self.published.lock().unwrap().push(E::KIND.to_string());
    }
}
