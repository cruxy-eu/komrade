//! The stores of the fleet and the directories of its factories in memory: for tests, and for `komrade-dev`.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard};

use komrade_kernel::{FactoryName, WorkspaceAddress};

use crate::contracts::{
    DirectoryStore, DirectoryStoreError, FactoryDirs, FactoryDirsError, FactoryWorkspaces,
    FactoryWorkspacesError, FleetStores, FoundClone,
};
use crate::directory::FleetDirectory;
use crate::factory_dir::FactoryDir;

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

    /// From now on the store fails whatever it is asked, and keeps what it kept.
    pub fn fail(&self) {
        self.locked().unavailable = true;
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

/// Directories in memory: every one is there as soon as it is made, and holds the clones it is told of.
#[derive(Debug, Default)]
pub struct MemoryFactoryDirs {
    clones: BTreeSet<FoundClone>,
    refused: Option<FactoryDir>,
}

impl MemoryFactoryDirs {
    /// Directories that hold `clones`, each below the directories its path is below.
    pub fn holding(clones: impl IntoIterator<Item = FoundClone>) -> Self {
        Self {
            clones: clones.into_iter().collect(),
            refused: None,
        }
    }

    /// The same directories, of which `directory` cannot be made.
    #[must_use]
    pub fn refusing(self, directory: FactoryDir) -> Self {
        Self {
            refused: Some(directory),
            ..self
        }
    }
}

impl FactoryDirs for MemoryFactoryDirs {
    async fn make(&self, directory: &FactoryDir) -> Result<FactoryDir, FactoryDirsError> {
        if self.refused.as_ref() == Some(directory) {
            return Err(FactoryDirsError {
                reason: "the directory in memory was made to fail".into(),
            });
        }
        Ok(directory.clone())
    }

    async fn clones_in(&self, directory: &FactoryDir) -> BTreeSet<FoundClone> {
        self.clones
            .iter()
            .filter(|clone| directory.holds(&clone.path))
            .cloned()
            .collect()
    }
}

/// The workspaces of the factories in memory: none, until it is told of some.
#[derive(Debug)]
pub struct MemoryFactoryWorkspaces {
    left: Mutex<Result<BTreeSet<WorkspaceAddress>, FactoryWorkspacesError>>,
}

impl Default for MemoryFactoryWorkspaces {
    fn default() -> Self {
        Self {
            left: Mutex::new(Ok(BTreeSet::new())),
        }
    }
}

impl MemoryFactoryWorkspaces {
    /// From now on `left` are the workspaces of every factory, or they are not known.
    pub fn state(&self, left: Result<BTreeSet<WorkspaceAddress>, FactoryWorkspacesError>) {
        *self.locked() = left;
    }

    fn locked(&self) -> MutexGuard<'_, Result<BTreeSet<WorkspaceAddress>, FactoryWorkspacesError>> {
        self.left
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl FactoryWorkspaces for MemoryFactoryWorkspaces {
    async fn left_in(
        &self,
        factory: &FactoryName,
    ) -> Result<BTreeSet<WorkspaceAddress>, FactoryWorkspacesError> {
        let mut left = self.locked().clone()?;
        left.retain(|workspace| workspace.factory == *factory);
        Ok(left)
    }
}
