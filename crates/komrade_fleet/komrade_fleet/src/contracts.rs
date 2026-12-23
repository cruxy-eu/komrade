//! What the fleet needs from outside: a store for its directory, the directories of the factories on this machine,
//! and what is left in a factory that is to go.
//!
//! The core calls none of it: it says what to do in its outputs, and the edge does it.

use std::collections::BTreeSet;
use std::path::PathBuf;

use komrade_kernel::{FactoryName, Repository, WorkspaceAddress};

use crate::directory::FleetDirectory;
use crate::factory_dir::FactoryDir;

/// A clone, or a worktree of one, that the edge found in the directory of a factory.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FoundClone {
    /// Where it was found: what says whose it is.
    pub path: PathBuf,
    /// The repository that its `origin` names.
    pub repository: Repository,
}

/// Where a daemon keeps its copy of the fleet directory, whole.
pub trait DirectoryStore: Send + Sync {
    /// The directory that was kept, or `None` when none ever was: the daemon starts for the first time.
    ///
    /// # Errors
    ///
    /// [`DirectoryStoreError`] when what was kept cannot be read, also when it is no directory that this build
    /// reads: a store never takes a directory it cannot read for none, so a first start never replaces it.
    fn load(
        &self,
    ) -> impl Future<Output = Result<Option<FleetDirectory>, DirectoryStoreError>> + Send;

    /// Keeps `directory`, in place of the one that was kept.
    fn save(
        &self,
        directory: &FleetDirectory,
    ) -> impl Future<Output = Result<(), DirectoryStoreError>> + Send;
}

/// Why the directory was not read or written where it is kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the fleet directory could not be read or written where it is kept: {reason}")]
pub struct DirectoryStoreError {
    pub reason: String,
}

/// Every store of the fleet, as one trait: what the fleet keeps in a daemon's archive.
pub trait FleetStores: Send + Sync {
    type DirectoryStore: DirectoryStore;

    fn directory(&self) -> &Self::DirectoryStore;
}

/// The directories of the factories on this machine, on its disk.
pub trait FactoryDirs: Send + Sync {
    /// Makes `directory`, with those above it, when it is not there, and returns it as this machine knows it, with
    /// every symbolic link in it followed. A directory that is there stays as it is.
    ///
    /// # Errors
    ///
    /// [`FactoryDirsError`] when it cannot be made, or something else than a directory is there.
    fn make(
        &self,
        directory: &FactoryDir,
    ) -> impl Future<Output = Result<FactoryDir, FactoryDirsError>> + Send;

    /// Every clone and worktree in `directory`, itself among them, of which `origin` names a repository.
    /// It looks into no hidden directory and into no checkout, and changes nothing.
    fn clones_in(
        &self,
        directory: &FactoryDir,
    ) -> impl Future<Output = BTreeSet<FoundClone>> + Send;
}

/// The workspaces of the factories, which another feature owns.
pub trait FactoryWorkspaces: Send + Sync {
    /// The workspaces left in the factory whose own name is `factory`, which hold back its removal. An archived one
    /// is not among them, nor is one that is a clone itself, which is only forgotten once the factory went.
    ///
    /// # Errors
    ///
    /// [`FactoryWorkspacesError`] when it is not known which there are, also when one is being made.
    fn left_in(
        &self,
        factory: &FactoryName,
    ) -> impl Future<Output = Result<BTreeSet<WorkspaceAddress>, FactoryWorkspacesError>> + Send;
}

/// Why it is not known which workspaces are left in a factory.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct FactoryWorkspacesError {
    pub reason: String,
}

/// Why a directory was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the directory could not be made: {reason}")]
pub struct FactoryDirsError {
    pub reason: String,
}
