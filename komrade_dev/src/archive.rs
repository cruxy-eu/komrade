//! The archive of `komrade-dev`: the archive context, written over stores in memory.

use std::sync::Arc;

use komrade_archive::ArchiveContext;
use komrade_fleet::{FleetDirectory, FleetStores, MemoryDirectoryStore, MemoryFleetStores};
use komrade_review::ReviewStores;
use komrade_review_memory::{MemoryChangeMarksStore, MemoryKnownPullRequestsStore, MemoryStores};

/// What `komrade-dev` keeps: a store in memory for everything a komrade keeps, gone when it stops.
///
/// `komrade daemon` writes the same context over its database. A clone is the same archive, so each feature is
/// handed it as its own stores.
#[derive(Clone, Default)]
pub struct DevArchive {
    review: Arc<MemoryStores>,
    fleet: Arc<MemoryFleetStores>,
}

impl DevArchive {
    /// An archive that has kept `directory` for the fleet, and nothing for review.
    pub fn with(directory: FleetDirectory) -> Self {
        Self {
            review: Arc::default(),
            fleet: Arc::new(MemoryFleetStores::over(MemoryDirectoryStore::with(
                directory,
            ))),
        }
    }
}

impl ReviewStores for DevArchive {
    type KnownPullRequestsStore = MemoryKnownPullRequestsStore;
    type ChangeMarksStore = MemoryChangeMarksStore;

    fn known_pull_requests(&self) -> &MemoryKnownPullRequestsStore {
        self.review.known_pull_requests()
    }

    fn change_marks(&self) -> &MemoryChangeMarksStore {
        self.review.change_marks()
    }
}

impl FleetStores for DevArchive {
    type DirectoryStore = MemoryDirectoryStore;

    fn directory(&self) -> &MemoryDirectoryStore {
        self.fleet.directory()
    }
}

impl ArchiveContext for DevArchive {}
