mod cli;
mod gitoxide;
mod mock;

pub use cli::CliBackend;
pub use gitoxide::GitoxideBackend;
pub use mock::MockGitBackend;

use std::path::PathBuf;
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

pub trait GitBackend {
    fn repo_root(&self) -> Result<PathBuf, GitError>;

    fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), GitError>;

    fn branch_exists(&self, name: &str) -> Result<bool, GitError>;

    fn add_worktree(&self, path: &PathBuf, branch: &str) -> Result<(), GitError>;

    fn current_branch(&self) -> Result<String, GitError>;

    fn default_branch(&self) -> Result<String, GitError>;
}
