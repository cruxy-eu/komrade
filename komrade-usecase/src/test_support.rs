//! Shared test scaffolding for usecase tests.
//!
//! [`TestApp`] wires a mock context + event bus into a [`Dispatcher`] so a test
//! is one line to set up. The mocks let a test assert on the actual events and
//! errors it produced, never on internals.

use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use komrade_counter::{Counter, CounterError, Counters};
use komrade_issue::{Issue, IssueRepository, IssueRepositoryError};
use komrade_kernel::IssueNumber;
use komrade_workflow::Workflow;

use crate::usecases::create_issue::IssueCreatedEvent;
use crate::{Command, Dispatcher, Event, EventSink, UseCaseContext};

// --- mock repository -------------------------------------------------------

#[derive(Clone, Default)]
struct MockRepo {
    issues: Arc<Mutex<Vec<Issue>>>,
    fail_saves: Arc<AtomicBool>,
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
        if self.fail_saves.load(Ordering::Relaxed) {
            return Err(IssueRepositoryError::Backend("save failed (test)".into()));
        }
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

// --- mock counter ----------------------------------------------------------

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

// --- mock context ----------------------------------------------------------

#[derive(Clone, Default)]
struct MockContext {
    issues: MockRepo,
    counters: MemCounters,
}

impl MockContext {
    /// Make every `save` fail, to exercise a command's infrastructure channel.
    fn fail_saves(&self) {
        self.issues.fail_saves.store(true, Ordering::Relaxed);
    }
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

/// A ready-to-use usecase environment: a mock context + event bus wired into a
/// [`Dispatcher`]. Dispatch a command, then assert on the returned event/error
/// and on what was published — one line to set up.
pub(crate) struct TestApp {
    context: MockContext,
    events: MockEventBus<IssueCreatedEvent>,
    dispatcher: Dispatcher<MockContext, MockEventBus<IssueCreatedEvent>>,
}

impl TestApp {
    pub(crate) fn new() -> Self {
        let context = MockContext::default();
        let events = MockEventBus::default();
        let dispatcher = Dispatcher::new(context.clone(), events.clone());
        Self {
            context,
            events,
            dispatcher,
        }
    }

    /// Configure the store so every `save` fails, for exercising a command's
    /// infrastructure error.
    pub(crate) fn failing_saves(self) -> Self {
        self.context.fail_saves();
        self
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
