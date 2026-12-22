//! What workspaces need from outside: a store.
//!
//! The core calls none of it: it says what to do in its outputs, and the edge does it.

use std::collections::BTreeSet;

use komrade_kernel::{FactoryName, WorkspaceAddress};

use crate::workspace::Workspace;

/// Where the hub of a factory keeps its workspaces, each whole.
pub trait WorkspaceStore: Send + Sync {
    /// What was kept of `factory`.
    ///
    /// # Errors
    ///
    /// [`WorkspaceStoreError`] when it cannot be read, also when one workspace is none that this build reads: one
    /// that was left out would have its name handed out again.
    fn load(
        &self,
        factory: &FactoryName,
    ) -> impl Future<Output = Result<KeptWorkspaces, WorkspaceStoreError>> + Send;

    /// Keeps `workspace`, in place of what was kept under its address.
    fn save(
        &self,
        workspace: &Workspace,
    ) -> impl Future<Output = Result<(), WorkspaceStoreError>> + Send;

    /// Forgets the workspace at `address`, and keeps that its name was used.
    fn remove(
        &self,
        address: &WorkspaceAddress,
    ) -> impl Future<Output = Result<(), WorkspaceStoreError>> + Send;
}

/// What a store keeps of one factory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeptWorkspaces {
    /// Its workspaces, by their addresses.
    pub workspaces: Vec<Workspace>,
    /// The addresses of those that were removed: none is handed out again.
    pub retired: BTreeSet<WorkspaceAddress>,
}

/// Why workspaces were not read or written where they are kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the workspaces could not be read or written where they are kept: {reason}")]
pub struct WorkspaceStoreError {
    pub reason: String,
}

/// Every store of workspaces, as one trait: what the feature keeps in a daemon's archive.
pub trait WorkspaceStores: Send + Sync {
    type WorkspaceStore: WorkspaceStore;

    fn workspaces(&self) -> &Self::WorkspaceStore;
}
