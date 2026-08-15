//! The single dependency-injection facade for usecases.
//!
//! `IssueRepository` / `Counters` return `impl Future` (RPITIT) and so are not
//! object-safe; usecases are generic over `C: UseCaseContext` rather than
//! boxing. Putting every backend capability (and the workflow) on one facade
//! means the DI surface never grows an associated type per usecase — new
//! usecases just call `cx.<thing>()`.

use komrade_counter::Counters;
use komrade_issue::IssueRepository;
use komrade_workflow::Workflow;

/// Everything a usecase can reach for.
pub trait UseCaseContext: Send + Sync {
    type Issues: IssueRepository;
    type Counters: Counters;

    /// The issue repository.
    fn issues(&self) -> Self::Issues;

    /// The named-counter registry.
    fn counters(&self) -> Self::Counters;

    /// The active workflow (phase definitions).
    fn workflow(&self) -> Workflow;
}
