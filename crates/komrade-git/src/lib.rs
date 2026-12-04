mod bare;
pub mod command;
mod gitoxide;
mod repo_url;

#[cfg(any(test, feature = "test-support"))]
mod mock;
#[cfg(any(test, feature = "test-support"))]
pub use mock::MockGitBackend;

pub use bare::{Access, BareClone, BareCloneError, CommitInfo, FetchError, FetchRef, OwnAccess};
pub use gitoxide::GitoxideBackend;
pub use repo_url::{GitRepoUrl, InvalidGitRepoUrl};

use std::fmt::Debug;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum GitError {
    #[error("Not a git repository")]
    NotARepository,
    #[error("Failed to open repository: {0}")]
    OpenError(String),
    #[error("Worktree operation failed: {0}")]
    WorktreeError(String),
    #[error("Failed to create branch: {0}")]
    BranchError(String),
    #[error("Branch already exists: {0}")]
    BranchExists(String),
    #[error("Worktree already exists at: {0}")]
    WorktreeExists(String),
    #[error("Git command failed: {0}")]
    CommandError(String),
    #[error("{0}")]
    Other(String),
}

/// Aggregated git status for a working directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatus {
    pub uncommitted: u32,
    pub unpushed: u32,
    pub lines_added: u32,
    pub lines_removed: u32,
}

/// A worktree of a repository: the main one, if the repository is not bare,
/// and every linked one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    /// `None` when HEAD is detached or unborn.
    pub branch: Option<String>,
}

pub trait GitBackend: Debug {
    fn repo_root(&self) -> Result<PathBuf, GitError>;

    /// All worktrees of the repository, the bare repository excluded.
    fn list_worktrees(&self) -> Result<Vec<Worktree>, GitError>;

    fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), GitError>;

    fn branch_exists(&self, name: &str) -> Result<bool, GitError>;

    fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError>;

    fn current_branch(&self) -> Result<String, GitError>;

    fn default_branch(&self) -> Result<String, GitError>;

    fn has_uncommitted_changes(&self, worktree_path: &Path) -> Result<bool, GitError>;

    fn has_unpushed_commits(&self, worktree_path: &Path) -> Result<bool, GitError>;

    fn status(&self, path: &Path, base_branch: Option<&str>) -> Result<GitStatus, GitError>;

    fn remove_worktree(&self, worktree_path: &Path, force: bool) -> Result<(), GitError>;

    /// Remove stale worktree entries whose working directories no longer exist.
    fn prune_worktrees(&self) -> Result<(), GitError>;

    /// The subset of `paths` that git ignores in the worktree at `worktree_path`.
    fn ignored(&self, worktree_path: &Path, paths: &[PathBuf]) -> Result<Vec<PathBuf>, GitError>;
}

impl GitBackend for Box<dyn GitBackend> {
    fn repo_root(&self) -> Result<PathBuf, GitError> {
        (**self).repo_root()
    }

    fn list_worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        (**self).list_worktrees()
    }

    fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), GitError> {
        (**self).create_branch(name, start_point)
    }

    fn branch_exists(&self, name: &str) -> Result<bool, GitError> {
        (**self).branch_exists(name)
    }

    fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError> {
        (**self).add_worktree(path, branch)
    }

    fn current_branch(&self) -> Result<String, GitError> {
        (**self).current_branch()
    }

    fn default_branch(&self) -> Result<String, GitError> {
        (**self).default_branch()
    }

    fn has_uncommitted_changes(&self, worktree_path: &Path) -> Result<bool, GitError> {
        (**self).has_uncommitted_changes(worktree_path)
    }

    fn has_unpushed_commits(&self, worktree_path: &Path) -> Result<bool, GitError> {
        (**self).has_unpushed_commits(worktree_path)
    }

    fn status(&self, path: &Path, base_branch: Option<&str>) -> Result<GitStatus, GitError> {
        (**self).status(path, base_branch)
    }

    fn remove_worktree(&self, worktree_path: &Path, force: bool) -> Result<(), GitError> {
        (**self).remove_worktree(worktree_path, force)
    }

    fn prune_worktrees(&self) -> Result<(), GitError> {
        (**self).prune_worktrees()
    }

    fn ignored(&self, worktree_path: &Path, paths: &[PathBuf]) -> Result<Vec<PathBuf>, GitError> {
        (**self).ignored(worktree_path, paths)
    }
}

impl<T: GitBackend + ?Sized> GitBackend for &T {
    fn repo_root(&self) -> Result<PathBuf, GitError> {
        (**self).repo_root()
    }

    fn list_worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        (**self).list_worktrees()
    }

    fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), GitError> {
        (**self).create_branch(name, start_point)
    }

    fn branch_exists(&self, name: &str) -> Result<bool, GitError> {
        (**self).branch_exists(name)
    }

    fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError> {
        (**self).add_worktree(path, branch)
    }

    fn current_branch(&self) -> Result<String, GitError> {
        (**self).current_branch()
    }

    fn default_branch(&self) -> Result<String, GitError> {
        (**self).default_branch()
    }

    fn has_uncommitted_changes(&self, worktree_path: &Path) -> Result<bool, GitError> {
        (**self).has_uncommitted_changes(worktree_path)
    }

    fn has_unpushed_commits(&self, worktree_path: &Path) -> Result<bool, GitError> {
        (**self).has_unpushed_commits(worktree_path)
    }

    fn status(&self, path: &Path, base_branch: Option<&str>) -> Result<GitStatus, GitError> {
        (**self).status(path, base_branch)
    }

    fn remove_worktree(&self, worktree_path: &Path, force: bool) -> Result<(), GitError> {
        (**self).remove_worktree(worktree_path, force)
    }

    fn prune_worktrees(&self) -> Result<(), GitError> {
        (**self).prune_worktrees()
    }

    fn ignored(&self, worktree_path: &Path, paths: &[PathBuf]) -> Result<Vec<PathBuf>, GitError> {
        (**self).ignored(worktree_path, paths)
    }
}
