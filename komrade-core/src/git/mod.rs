mod cli;
mod command;
mod gitoxide;
mod mock;

pub use cli::CliBackend;
pub use gitoxide::GitoxideBackend;
pub use mock::MockGitBackend;

use std::fmt::Debug;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum GitError {
    #[error("Not a git repository")]
    NotARepository,
    #[error("Failed to open repository: {0}")]
    OpenError(String),
    #[error("Failed to create worktree: {0}")]
    WorktreeError(String),
    #[error("Failed to create branch: {0}")]
    BranchError(String),
    #[error("Branch already exists: {0}")]
    BranchExists(String),
    #[error("Worktree already exists at: {0}")]
    WorktreeExists(String),
    #[error("Git command failed: {0}")]
    CommandError(String),
}

pub trait GitBackend: Debug {
    fn repo_root(&self) -> Result<PathBuf, GitError>;

    fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), GitError>;

    fn branch_exists(&self, name: &str) -> Result<bool, GitError>;

    fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError>;

    fn current_branch(&self) -> Result<String, GitError>;

    fn default_branch(&self) -> Result<String, GitError>;

    fn has_uncommitted_changes(&self, worktree_path: &Path) -> Result<bool, GitError>;

    fn has_unpushed_commits(&self, worktree_path: &Path) -> Result<bool, GitError>;

    fn remove_worktree(&self, worktree_path: &Path, force: bool) -> Result<(), GitError>;
}
