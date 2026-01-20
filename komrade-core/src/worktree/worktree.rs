//! Worktree domain object representing a git worktree.

use crate::git::GitError;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Represents a git worktree at a specific path.
#[derive(Debug, Clone)]
pub struct Worktree {
    path: PathBuf,
}

impl Worktree {
    /// Create a new Worktree reference from a path.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Get the path to the worktree.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Check if the worktree directory exists.
    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    /// Check if the worktree has uncommitted changes.
    pub fn has_uncommitted_changes(&self) -> Result<bool, GitError> {
        let output = Command::new("git")
            .args(["-C", &self.path.display().to_string(), "status", "--porcelain"])
            .output()
            .map_err(|e| GitError::CommandError(e.to_string()))?;

        Ok(!output.stdout.is_empty())
    }

    /// Check if the worktree has unpushed commits.
    pub fn has_unpushed_commits(&self) -> Result<bool, GitError> {
        // First check if there's an upstream configured
        let upstream = Command::new("git")
            .args([
                "-C",
                &self.path.display().to_string(),
                "rev-parse",
                "--abbrev-ref",
                "@{u}",
            ])
            .output();

        // If no upstream, we can't check for unpushed commits
        if upstream.is_err() || !upstream.as_ref().unwrap().status.success() {
            return Ok(false);
        }

        // Check for commits that are ahead of upstream
        let output = Command::new("git")
            .args([
                "-C",
                &self.path.display().to_string(),
                "log",
                "@{u}..",
                "--oneline",
            ])
            .output()
            .map_err(|e| GitError::CommandError(e.to_string()))?;

        Ok(!output.stdout.is_empty())
    }

    /// Remove the worktree.
    pub fn remove(&self, force: bool) -> Result<(), GitError> {
        let path_str = self.path.display().to_string();
        let mut args = vec!["worktree", "remove", &path_str];

        if force {
            args.push("--force");
        }

        let output = Command::new("git")
            .args(&args)
            .output()
            .map_err(|e| GitError::CommandError(e.to_string()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(GitError::WorktreeError(stderr.to_string()));
        }

        Ok(())
    }
}

impl From<PathBuf> for Worktree {
    fn from(path: PathBuf) -> Self {
        Self::new(path)
    }
}

impl From<&Path> for Worktree {
    fn from(path: &Path) -> Self {
        Self::new(path.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_worktree_new() {
        let wt = Worktree::new("/tmp/test");
        assert_eq!(wt.path(), Path::new("/tmp/test"));
    }

    #[test]
    fn test_worktree_from_path() {
        let wt: Worktree = PathBuf::from("/tmp/test").into();
        assert_eq!(wt.path(), Path::new("/tmp/test"));
    }
}
