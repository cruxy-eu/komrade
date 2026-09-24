//! Capability traits usecases pull their dependencies through.
//!
//! `IssueRepository` / `Counters` return `impl Future` (RPITIT) and so are not
//! object-safe; usecases are generic over their context rather than boxing.
//! Each command bounds its context with only the capabilities it uses, so a
//! test double stubs exactly what the command touches, and a new capability is
//! a new trait — extension, never surgery on a shared facade.

use chrono::{DateTime, Utc};
use komrade_counter::Counters;
use komrade_issue::IssueRepository;
use komrade_workflow::Workflow;

/// A context that provides the issue repository.
pub trait HasIssues: Send + Sync {
    type Issues: IssueRepository;

    /// The issue repository.
    fn issues(&self) -> Self::Issues;
}

/// A context that provides the named-counter registry.
pub trait HasCounters: Send + Sync {
    type Counters: Counters;

    /// The named-counter registry.
    fn counters(&self) -> Self::Counters;
}

/// A context that tells the time; the core never reads the clock itself.
pub trait HasClock: Send + Sync {
    /// The current time.
    fn now(&self) -> DateTime<Utc>;
}

/// A context that provides the active workflow.
pub trait HasWorkflow: Send + Sync {
    /// The active workflow (phase definitions).
    fn workflow(&self) -> Workflow;
}
