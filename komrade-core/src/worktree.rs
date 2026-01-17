use crate::git::{GitBackend, GitError};
use std::path::PathBuf;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum WorktreeError {
    #[error("Git error: {0}")]
    GitError(#[from] GitError),
    #[error("Parent directory does not exist: {0}")]
    ParentNotFound(String),
}

pub struct WorktreeManager {
    git: Box<dyn GitBackend>,
}

impl WorktreeManager {
    pub fn new(git: Box<dyn GitBackend>) -> Self {
        Self { git }
    }

    pub fn create(&self, branch_name: &str, dir_name: &str) -> Result<PathBuf, WorktreeError> {
        let repo_root = self.git.repo_root()?;

        let parent_dir = repo_root
            .parent()
            .ok_or_else(|| WorktreeError::ParentNotFound(repo_root.display().to_string()))?;

        let worktree_path = parent_dir.join(dir_name);

        if !self.git.branch_exists(branch_name)? {
            self.git.create_branch(branch_name, None)?;
        }

        self.git.add_worktree(&worktree_path, branch_name)?;

        Ok(worktree_path)
    }
}
