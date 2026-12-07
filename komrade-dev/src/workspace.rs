//! The workspace of `komrade-dev`: the workspace context, written over stores in memory.

use komrade_review::ReviewStores;
use komrade_review_memory::{MemoryKnownPullRequestsStore, MemoryStores};
use komrade_workspace::WorkspaceContext;

/// What `komrade-dev` keeps: a store in memory for everything a komrade keeps, gone when it stops.
///
/// `komrade daemon` writes the same context over its database.
#[derive(Default)]
pub struct DevWorkspace {
    review: MemoryStores,
}

impl DevWorkspace {
    /// A workspace that holds nothing.
    pub fn new() -> Self {
        Self::default()
    }
}

impl ReviewStores for DevWorkspace {
    type KnownPullRequestsStore = MemoryKnownPullRequestsStore;

    fn known_pull_requests(&self) -> &MemoryKnownPullRequestsStore {
        self.review.known_pull_requests()
    }
}

impl WorkspaceContext for DevWorkspace {}
