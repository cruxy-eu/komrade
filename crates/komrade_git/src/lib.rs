//! Git behind a contract, and the one crate that knows gitoxide.
//!
//! - [`GitBackend`] is opened in a repository of mine, and [`GitoxideBackend`] fills it.
//! - [`GitClone`] is a bare clone that komrade keeps for itself. It starts no `git` command.
//! - The module [`command`] runs the `git` program.
//! - [`read_file`] reads one file of a checkout of mine, and says which commit has it so.
//! - [`HeadWatch`] and [`IndexWatch`] say when git wrote something. Neither polls, and neither watches a working tree.

mod around;
mod branches;
mod clone;
pub mod command;
mod file_read;
mod gitoxide;
mod gitoxide_clone;
mod head_watch;
mod index_watch;
mod repo_url;
mod search;

#[cfg(any(test, feature = "test-support"))]
mod mock;
#[cfg(any(test, feature = "test-support"))]
mod mock_clone;
#[cfg(any(test, feature = "test-support"))]
mod test_program;
#[cfg(any(test, feature = "test-support"))]
pub use mock::MockGitBackend;
#[cfg(any(test, feature = "test-support"))]
pub use mock_clone::{MockFetch, MockGitClone};
#[cfg(any(test, feature = "test-support"))]
pub use test_program::write_program;

pub use around::{is_checkout, repository_around};
pub use branches::{BranchHead, BranchHeadsError};
pub use clone::{
    Access, CloneCondition, CommitInfo, FetchError, FetchRef, GitClone, GitCloneError, GitFile,
    OwnAccess,
};
pub use file_read::{FileRead, FileReadError, ReadAs, ReadFrom, read_file};
pub use gitoxide::GitoxideBackend;
pub use gitoxide_clone::GitoxideClone;
pub use head_watch::{HeadWatch, HeadWatchError, HeadsChange};
pub use index_watch::{IndexWatch, IndexWatchError};
pub use repo_url::{GitRepoUrl, InvalidGitRepoUrl};
pub use search::{CheckoutKind, FoundCheckout, SearchedDirectory, checkouts_in};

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
    #[error(
        "which branch of `{}` is its default is not known: name the branch to start from",
        clone.display()
    )]
    NoDefaultBranch { clone: PathBuf },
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

/// The work in a worktree that is nowhere else, its submodules among it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsavedWork {
    /// The files that are changed or new, and not committed, as [`command::uncommitted_changes`] counts them.
    pub uncommitted: usize,
    pub commits: CommitsAt,
}

/// The commits that would go with a worktree, and that no branch of a remote has, as last fetched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitsAt {
    /// None in a repository that has no commit.
    pub head: Option<HeadCommit>,
    /// Those of a branch that is being rebased, without what is up to `head`.
    pub in_rebase: usize,
    pub in_submodules: UnpushedCommits,
}

impl CommitsAt {
    /// Those of the worktree itself and of its submodules.
    pub fn all(&self) -> UnpushedCommits {
        let mut all = self.in_submodules;
        all.unpushed += self.in_rebase;
        all.unpushed += self.head.as_ref().map_or(0, |head| head.unpushed);
        all
    }
}

/// The commit that a worktree has checked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadCommit {
    /// The hash git gives it.
    pub commit: String,
    /// How many commits up to this one no remote is known to have.
    pub unpushed: usize,
}

/// The commits that no branch of a remote has, as last fetched.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnpushedCommits {
    pub unpushed: usize,
    /// Those that only a tag holds, in a repository with a remote: the remote may have the tag, and git does not know.
    pub only_tagged: usize,
}

impl std::ops::AddAssign for UnpushedCommits {
    fn add_assign(&mut self, other: Self) {
        self.unpushed += other.unpushed;
        self.only_tagged += other.only_tagged;
    }
}

/// A worktree of a repository: the main one, if the repository is not bare,
/// and every linked one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    /// `None` when HEAD is detached; the branch HEAD names when it has no
    /// commit yet.
    pub branch: Option<String>,
}

/// Git, as komrade uses it: what it asks of the repository that the backend was opened in, and the factory of
/// the bare clones that komrade keeps for itself ([`GitClone`]), as `PtyBackend` is the factory of a `Pty`.
pub trait GitBackend: Debug {
    /// The handle to a bare clone that this backend opens.
    /// A backend behind `dyn` opens none: it has no one type of clone to hand out.
    type Clone: GitClone
    where
        Self: Sized;

    /// The bare clone at `path`, which komrade alone writes, and into which a fetch gets in as `access` says.
    ///
    /// It needs no repository: the clone is no part of the one that the backend was opened in.
    /// Nothing is written: the clone is made on disk when something is first fetched into it.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when the path holds something else than a clone.
    fn open_clone(&self, path: &Path, access: Access) -> exn::Result<Self::Clone, GitCloneError>
    where
        Self: Sized;

    /// Reads every file of the bare clone at `path`, and says whether it is whole. That takes as long as reading all of
    /// it. Nobody may write into the clone meanwhile.
    fn clone_condition(&self, path: &Path) -> CloneCondition;

    /// Gives the bare clone at `path` another name next to it, which it returns, so the path is free for a new one.
    /// Nothing of it is deleted.
    ///
    /// # Errors
    ///
    /// [`GitCloneError::Failed`] when it could not be renamed.
    fn put_clone_aside(&self, path: &Path) -> exn::Result<PathBuf, GitCloneError>;

    fn repo_root(&self) -> Result<PathBuf, GitError>;

    /// All worktrees of the repository, the bare repository excluded.
    fn list_worktrees(&self) -> Result<Vec<Worktree>, GitError>;

    fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), GitError>;

    fn branch_exists(&self, name: &str) -> Result<bool, GitError>;

    fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError>;

    fn current_branch(&self) -> Result<String, GitError>;

    fn default_branch(&self) -> Result<String, GitError>;

    fn has_uncommitted_changes(&self, worktree_path: &Path) -> Result<bool, GitError>;

    /// Whether the branch is ahead of the one it follows. One that follows none passes, whatever it holds: before a
    /// worktree goes, ask [`command::unsaved_work`].
    fn has_unpushed_commits(&self, worktree_path: &Path) -> Result<bool, GitError>;

    fn remove_worktree(&self, worktree_path: &Path, force: bool) -> Result<(), GitError>;

    /// Remove stale worktree entries whose working directories no longer exist.
    fn prune_worktrees(&self) -> Result<(), GitError>;

    /// Every local branch of the repository, by name, with the commit it is at and when that was committed.
    /// It reads refs and commits alone, and no worktree.
    ///
    /// # Errors
    ///
    /// [`BranchHeadsError::Failed`] when the backend is in no repository, or its branches could not be read.
    fn branch_heads(&self) -> exn::Result<Vec<BranchHead>, BranchHeadsError>;
}

impl<T: GitBackend> GitBackend for &T {
    type Clone = T::Clone;

    fn open_clone(&self, path: &Path, access: Access) -> exn::Result<Self::Clone, GitCloneError> {
        (**self).open_clone(path, access)
    }

    fn clone_condition(&self, path: &Path) -> CloneCondition {
        (**self).clone_condition(path)
    }

    fn put_clone_aside(&self, path: &Path) -> exn::Result<PathBuf, GitCloneError> {
        (**self).put_clone_aside(path)
    }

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

    fn remove_worktree(&self, worktree_path: &Path, force: bool) -> Result<(), GitError> {
        (**self).remove_worktree(worktree_path, force)
    }

    fn prune_worktrees(&self) -> Result<(), GitError> {
        (**self).prune_worktrees()
    }

    fn branch_heads(&self) -> exn::Result<Vec<BranchHead>, BranchHeadsError> {
        (**self).branch_heads()
    }
}
