//! Worktree domain object representing a git worktree.

use crate::git::{GitBackend, GitError, GitoxideBackend};
use std::convert::TryFrom;
use std::fmt;
use std::path::{Path, PathBuf};

/// Represents a git worktree at a specific path.
pub struct Worktree {
    path: PathBuf,
    git: Box<dyn GitBackend>,
}

impl fmt::Debug for Worktree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Worktree")
            .field("path", &self.path)
            .field("git", &self.git)
            .finish()
    }
}

impl Worktree {
    /// Create a new Worktree reference from a path.
    ///
    /// This attempts to discover a git repository at or above the given path.
    /// If that fails, it tries to discover a repository from the current directory.
    ///
    /// # Errors
    ///
    /// Returns an error if no git repository can be found.
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, GitError> {
        use crate::config::GitConfig;
        let path = path.into();
        let git: Box<dyn GitBackend> =
            if let Ok(backend) = GitoxideBackend::open(Some(&path), GitConfig::default()) {
                Box::new(backend)
            } else {
                Box::new(GitoxideBackend::open(None, GitConfig::default())?)
            };
        Ok(Self { path, git })
    }

    /// Create a new Worktree with a custom git backend.
    pub fn with_backend(path: impl Into<PathBuf>, git: Box<dyn GitBackend>) -> Self {
        Self {
            path: path.into(),
            git,
        }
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
        self.git.has_uncommitted_changes(&self.path)
    }

    /// Check if the worktree has unpushed commits.
    pub fn has_unpushed_commits(&self) -> Result<bool, GitError> {
        self.git.has_unpushed_commits(&self.path)
    }

    /// Remove the worktree.
    pub fn remove(&self, force: bool) -> Result<(), GitError> {
        self.git.remove_worktree(&self.path, force)
    }
}

impl TryFrom<PathBuf> for Worktree {
    type Error = GitError;

    fn try_from(path: PathBuf) -> Result<Self, Self::Error> {
        Self::new(path)
    }
}

impl TryFrom<&Path> for Worktree {
    type Error = GitError;

    fn try_from(path: &Path) -> Result<Self, Self::Error> {
        Self::new(path.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::MockGitBackend;

    #[test]
    fn test_worktree_with_backend() {
        let mock = MockGitBackend::new(PathBuf::from("/repo"));
        let wt = Worktree::with_backend("/tmp/test", Box::new(mock));
        assert_eq!(wt.path(), Path::new("/tmp/test"));
    }

    #[test]
    fn test_worktree_has_uncommitted_changes() {
        let mock =
            MockGitBackend::new(PathBuf::from("/repo")).with_uncommitted_changes("/tmp/test");
        let wt = Worktree::with_backend("/tmp/test", Box::new(mock));
        assert!(wt.has_uncommitted_changes().unwrap());
    }

    #[test]
    fn test_worktree_has_no_uncommitted_changes() {
        let mock = MockGitBackend::new(PathBuf::from("/repo"));
        let wt = Worktree::with_backend("/tmp/test", Box::new(mock));
        assert!(!wt.has_uncommitted_changes().unwrap());
    }

    #[test]
    fn test_worktree_has_unpushed_commits() {
        let mock = MockGitBackend::new(PathBuf::from("/repo")).with_unpushed_commits("/tmp/test");
        let wt = Worktree::with_backend("/tmp/test", Box::new(mock));
        assert!(wt.has_unpushed_commits().unwrap());
    }

    #[test]
    fn test_worktree_has_no_unpushed_commits() {
        let mock = MockGitBackend::new(PathBuf::from("/repo"));
        let wt = Worktree::with_backend("/tmp/test", Box::new(mock));
        assert!(!wt.has_unpushed_commits().unwrap());
    }
}
