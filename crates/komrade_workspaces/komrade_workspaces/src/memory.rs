//! The stores of workspaces in memory: for tests, and for `komrade-dev`.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use komrade_kernel::{FactoryName, WorkspaceAddress};

use crate::contracts::{KeptWorkspaces, WorkspaceStore, WorkspaceStoreError, WorkspaceStores};
use crate::workspace::Workspace;

/// A [`WorkspaceStore`] that keeps workspaces in memory, for as long as it lives.
#[derive(Debug, Default)]
pub struct MemoryWorkspaceStore {
    /// Each workspace by its address, and none where one was removed.
    kept: Mutex<BTreeMap<WorkspaceAddress, Option<Workspace>>>,
}

impl MemoryWorkspaceStore {
    /// A store that has kept nothing.
    pub fn new() -> Self {
        Self::default()
    }

    fn keep(&self, address: WorkspaceAddress, workspace: Option<Workspace>) {
        self.kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(address, workspace);
    }
}

impl WorkspaceStore for MemoryWorkspaceStore {
    async fn load(&self, factory: &FactoryName) -> Result<KeptWorkspaces, WorkspaceStoreError> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let mut loaded = KeptWorkspaces::default();
        for (address, workspace) in kept
            .iter()
            .filter(|(address, _)| &address.factory == factory)
        {
            match workspace {
                Some(workspace) => loaded.workspaces.push(workspace.clone()),
                None => {
                    loaded.retired.insert(address.clone());
                }
            }
        }
        Ok(loaded)
    }

    async fn save(&self, workspace: &Workspace) -> Result<(), WorkspaceStoreError> {
        self.keep(workspace.address.clone(), Some(workspace.clone()));
        Ok(())
    }

    async fn remove(&self, address: &WorkspaceAddress) -> Result<(), WorkspaceStoreError> {
        self.keep(address.clone(), None);
        Ok(())
    }
}

/// [`WorkspaceStores`] in memory.
#[derive(Debug, Default)]
pub struct MemoryWorkspaceStores {
    workspaces: MemoryWorkspaceStore,
}

impl MemoryWorkspaceStores {
    /// Stores that have kept nothing.
    pub fn new() -> Self {
        Self::default()
    }
}

impl WorkspaceStores for MemoryWorkspaceStores {
    type WorkspaceStore = MemoryWorkspaceStore;

    fn workspaces(&self) -> &MemoryWorkspaceStore {
        &self.workspaces
    }
}
