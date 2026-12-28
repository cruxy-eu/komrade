//! What the fleet needs from outside: a store for its directory and one for what the daemon polls, the directories
//! of the projects on this machine, and what is left in a project that is to go.
//!
//! The core calls none of it: it says what to do in its outputs, and the edge does it.

use std::collections::BTreeSet;
use std::path::PathBuf;

use komrade_kernel::{ProjectName, Repository, WorkspaceAddress};

use crate::directory::FleetDirectory;
use crate::health::PollingChoice;
use crate::project_dir::ProjectDir;

/// A clone, or a worktree of one, that the edge found in the directory of a project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FoundClone {
    /// Where it was found: what says whose it is.
    pub path: PathBuf,
    /// The repository that its `origin` names.
    pub repository: Repository,
}

/// The directory as a store read it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedDirectory {
    pub directory: FleetDirectory,
    pub read: ReadBack,
}

/// How much of what was kept is in what was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadBack {
    Whole,
    /// Some of it is kept that this build does not read. Saving the directory loses that.
    InPart,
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
    ) -> impl Future<Output = Result<Option<LoadedDirectory>, DirectoryStoreError>> + Send;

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

/// Where a daemon keeps what it was last told to poll.
pub trait PollingStore: Send + Sync {
    /// The choice that was kept, or `None` when none ever was.
    ///
    /// # Errors
    ///
    /// [`PollingStoreError`] when what was kept cannot be read, also when it is no choice that this build reads.
    fn load(&self)
    -> impl Future<Output = Result<Option<PollingChoice>, PollingStoreError>> + Send;

    /// Keeps `choice`, in place of the one that was kept.
    fn save(
        &self,
        choice: PollingChoice,
    ) -> impl Future<Output = Result<(), PollingStoreError>> + Send;
}

/// Why what the daemon was told to poll was not read or written where it is kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what the daemon polls could not be read or written where it is kept: {reason}")]
pub struct PollingStoreError {
    pub reason: String,
}

/// Every store of the fleet, as one trait: what the fleet keeps in a daemon's archive.
pub trait FleetStores: Send + Sync {
    type DirectoryStore: DirectoryStore;
    type PollingStore: PollingStore;

    fn directory(&self) -> &Self::DirectoryStore;

    fn polling(&self) -> &Self::PollingStore;
}

/// The directories of the projects on this machine, on its disk.
pub trait ProjectDirs: Send + Sync {
    /// Makes `directory`, with those above it, when it is not there, and returns it as this machine knows it, with
    /// every symbolic link in it followed. A directory that is there stays as it is.
    ///
    /// # Errors
    ///
    /// [`ProjectDirsError`] when it cannot be made, or something else than a directory is there.
    fn make(
        &self,
        directory: &ProjectDir,
    ) -> impl Future<Output = Result<ProjectDir, ProjectDirsError>> + Send;

    /// Every clone and worktree in `directory`, itself among them, of which `origin` names a repository.
    /// It looks into no hidden directory and into no checkout, and changes nothing.
    fn clones_in(
        &self,
        directory: &ProjectDir,
    ) -> impl Future<Output = BTreeSet<FoundClone>> + Send;
}

/// The workspaces of the projects, which another feature owns.
pub trait ProjectWorkspaces: Send + Sync {
    /// The workspaces left in the project whose own name is `project`, which hold back its removal. An archived one
    /// is not among them, nor is one that is a clone itself, which is only forgotten once the project went.
    ///
    /// # Errors
    ///
    /// [`ProjectWorkspacesError`] when it is not known which there are, also when one is being made.
    fn left_in(
        &self,
        project: &ProjectName,
    ) -> impl Future<Output = Result<BTreeSet<WorkspaceAddress>, ProjectWorkspacesError>> + Send;
}

/// Why it is not known which workspaces are left in a project.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct ProjectWorkspacesError {
    pub reason: String,
}

/// Why a directory was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the directory could not be made: {reason}")]
pub struct ProjectDirsError {
    pub reason: String,
}
