//! The workspace of `komrade-dev`: the workspace context, written over stores in memory.

use komrade_review::ReviewStores;
use komrade_review_memory::{MemoryForgeMemory, MemoryStores};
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
    type ForgeMemory = MemoryForgeMemory;

    fn forge_memory(&self) -> &MemoryForgeMemory {
        self.review.forge_memory()
    }
}

impl WorkspaceContext for DevWorkspace {}
