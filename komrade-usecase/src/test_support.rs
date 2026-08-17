//! Shared test scaffolding for usecase tests.
//!
//! [`TestApp`] wires a context + event bus into a [`Dispatcher`] so a test is
//! one line to set up. [`TestApp::new`] uses the default always-succeeding
//! mocks; a test that needs specific behaviour (e.g. a repository whose `save`
//! fails) defines that repository itself and passes a context built from it via
//! [`TestApp::with_context`] — the harness stays agnostic to failure modes.

use std::any::Any;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use komrade_counter::{Counter, CounterError, Counters};
use komrade_issue::{Issue, IssueRepository, IssueRepositoryError};
use komrade_kernel::IssueNumber;
use komrade_workflow::Workflow;

use crate::usecases::create_issue::IssueCreatedEvent;
use crate::{Command, Dispatcher, Event, EventSink, UseCaseContext};

// --- default mock repository (always succeeds) -----------------------------

#[derive(Clone, Default)]
pub(crate) struct MockRepo {
    issues: Arc<Mutex<Vec<Issue>>>,
}

#[async_trait::async_trait]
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

// --- configurable mock repository (per-instance behaviour via mockall) -----

mockall::mock! {
    pub Issues {}

    #[async_trait::async_trait]
    impl IssueRepository for Issues {
        async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError>;
        async fn get(&self, number: &IssueNumber) -> Result<Option<Issue>, IssueRepositoryError>;
        async fn save(&self, issue: Issue) -> Result<(), IssueRepositoryError>;
        async fn remove(&self, number: &IssueNumber) -> Result<(), IssueRepositoryError>;
    }
}

// --- mock counter ----------------------------------------------------------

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

// --- mock context (generic over the repository) ----------------------------

#[derive(Clone)]
pub(crate) struct MockContext<R = MockRepo> {
    issues: R,
    counters: MemCounters,
}

impl Default for MockContext<MockRepo> {
    fn default() -> Self {
        Self {
            issues: MockRepo::default(),
            counters: MemCounters::default(),
        }
    }
}

impl<R> MockContext<R> {
    /// Replace the issue repository (e.g. with a configured mock).
    pub(crate) fn set_issues(
        self,
        issues: impl IssueRepository + 'static,
    ) -> MockContext<std::sync::Arc<dyn IssueRepository>> {
        MockContext {
            issues: std::sync::Arc::new(issues),
            counters: self.counters,
        }
    }
}

impl<R: IssueRepository + Clone> UseCaseContext for MockContext<R> {
    type Issues = R;
    type Counters = MemCounters;

    fn issues(&self) -> R {
        self.issues.clone()
    }

    fn counters(&self) -> MemCounters {
        self.counters.clone()
    }

    fn workflow(&self) -> Workflow {
        Workflow::default_workflow()
    }
}

// --- mock event bus --------------------------------------------------------

/// A test [`EventSink`] that records the actual event instances (of type `Ev`)
/// published to it, so tests assert on real events rather than their `KIND`.
struct MockEventBus<Ev> {
    published: Arc<Mutex<Vec<Ev>>>,
}

impl<Ev> Default for MockEventBus<Ev> {
    fn default() -> Self {
        Self {
            published: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl<Ev> Clone for MockEventBus<Ev> {
    fn clone(&self) -> Self {
        Self {
            published: Arc::clone(&self.published),
        }
    }
}

impl<Ev: Clone> MockEventBus<Ev> {
    fn published(&self) -> Vec<Ev> {
        self.published.lock().unwrap().clone()
    }
}

impl<Ev: Event + Clone> EventSink for MockEventBus<Ev> {
    fn publish<E: Event>(&self, event: &E) {
        let any: &dyn Any = event;
        if let Some(ev) = any.downcast_ref::<Ev>() {
            self.published.lock().unwrap().push(ev.clone());
        }
    }
}

// --- the test harness ------------------------------------------------------

/// A ready-to-use usecase environment: a context + event bus wired into a
/// [`Dispatcher`]. Dispatch a command, then assert on the returned event/error
/// and on what was published.
pub(crate) struct TestApp<Ctx = MockContext> {
    events: MockEventBus<IssueCreatedEvent>,
    dispatcher: Dispatcher<Ctx, MockEventBus<IssueCreatedEvent>>,
}

impl TestApp<MockContext> {
    /// A test app over the default, always-succeeding mocks.
    pub(crate) fn new() -> Self {
        Self::with_context(MockContext::default())
    }
}

impl<Ctx: UseCaseContext> TestApp<Ctx> {
    /// A test app over a caller-supplied context — e.g. one built from a
    /// repository defined in the test that fails in a specific way.
    pub(crate) fn with_context(context: Ctx) -> Self {
        let events = MockEventBus::default();
        let dispatcher = Dispatcher::new(context, events.clone());
        Self { events, dispatcher }
    }

    /// Run a command through the dispatcher (which publishes its success event).
    pub(crate) async fn dispatch<Cmd: Command>(
        &self,
        command: Cmd,
    ) -> exn::Result<Cmd::Ok, Cmd::Error> {
        self.dispatcher.dispatch(command).await
    }

    /// The events published so far, in order.
    pub(crate) fn published(&self) -> Vec<IssueCreatedEvent> {
        self.events.published()
    }

    /// Whether nothing was published.
    pub(crate) fn nothing_published(&self) -> bool {
        self.events.published().is_empty()
    }
}
