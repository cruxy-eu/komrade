//! The stores of the fleet in memory: for tests, and for `komrade-dev`.

use std::sync::{Mutex, MutexGuard};

use crate::contracts::{DirectoryStore, DirectoryStoreError, FleetStores};
use crate::directory::FleetDirectory;

/// A [`DirectoryStore`] that keeps the directory in memory, for as long as it lives.
#[derive(Debug, Default)]
pub struct MemoryDirectoryStore {
    kept: Mutex<Kept>,
}

#[derive(Debug, Default)]
struct Kept {
    directory: Option<FleetDirectory>,
    unavailable: bool,
}

impl MemoryDirectoryStore {
    /// A store that has kept no directory.
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that has kept `directory`.
    pub fn with(directory: FleetDirectory) -> Self {
        Self {
            kept: Mutex::new(Kept {
                directory: Some(directory),
                unavailable: false,
            }),
        }
    }

    /// A store that fails whatever it is asked.
    pub fn unavailable() -> Self {
        Self {
            kept: Mutex::new(Kept {
                directory: None,
                unavailable: true,
            }),
        }
    }

    /// The directory it keeps now.
    pub fn kept(&self) -> Option<FleetDirectory> {
        self.locked().directory.clone()
    }

    fn locked(&self) -> MutexGuard<'_, Kept> {
        self.kept
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

const UNAVAILABLE: &str = "the store in memory was made to fail";

impl DirectoryStore for MemoryDirectoryStore {
    async fn load(&self) -> Result<Option<FleetDirectory>, DirectoryStoreError> {
        let kept = self.locked();
        if kept.unavailable {
            return Err(DirectoryStoreError {
                reason: UNAVAILABLE.into(),
            });
        }
        Ok(kept.directory.clone())
    }

    async fn save(&self, directory: &FleetDirectory) -> Result<(), DirectoryStoreError> {
        let mut kept = self.locked();
        if kept.unavailable {
            return Err(DirectoryStoreError {
                reason: UNAVAILABLE.into(),
            });
        }
        kept.directory = Some(directory.clone());
        Ok(())
    }
}

/// Every store of the fleet in memory.
#[derive(Debug, Default)]
pub struct MemoryFleetStores {
    directory: MemoryDirectoryStore,
}

impl MemoryFleetStores {
    /// Stores that have kept nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores over `directory`.
    pub fn over(directory: MemoryDirectoryStore) -> Self {
        Self { directory }
    }
}

impl FleetStores for MemoryFleetStores {
    type DirectoryStore = MemoryDirectoryStore;

    fn directory(&self) -> &MemoryDirectoryStore {
        &self.directory
    }
}
