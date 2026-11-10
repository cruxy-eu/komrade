use crate::{GitBackend, GitError, GitStatus, Worktree};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A mock git backend for testing purposes.
#[derive(Debug, Default)]
pub struct MockGitBackend {
    repo_root: PathBuf,
    branches: RefCell<HashSet<String>>,
    worktrees: RefCell<Vec<(PathBuf, String)>>,
    current_branch: String,
    default_branch: String,
    uncommitted_changes: RefCell<HashSet<PathBuf>>,
    unpushed_commits: RefCell<HashSet<PathBuf>>,
    removed_worktrees: RefCell<Vec<PathBuf>>,
    remove_error_paths: RefCell<HashSet<PathBuf>>,
    status_map: RefCell<HashMap<PathBuf, GitStatus>>,
    ignored: RefCell<HashSet<PathBuf>>,
}

impl MockGitBackend {
    pub fn new(repo_root: PathBuf) -> Self {
        Self {
            repo_root,
            branches: RefCell::new(HashSet::new()),
            worktrees: RefCell::new(Vec::new()),
            current_branch: "main".to_string(),
            default_branch: "main".to_string(),
            uncommitted_changes: RefCell::new(HashSet::new()),
            unpushed_commits: RefCell::new(HashSet::new()),
            removed_worktrees: RefCell::new(Vec::new()),
            remove_error_paths: RefCell::new(HashSet::new()),
            status_map: RefCell::new(HashMap::new()),
            ignored: RefCell::new(HashSet::new()),
        }
    }

    pub fn with_current_branch(mut self, branch: &str) -> Self {
        self.current_branch = branch.to_string();
        self
    }

    pub fn with_default_branch(mut self, branch: &str) -> Self {
        self.default_branch = branch.to_string();
        self
    }

    pub fn with_branch(self, branch: &str) -> Self {
        self.branches.borrow_mut().insert(branch.to_string());
        self
    }

    pub fn with_uncommitted_changes(self, path: impl Into<PathBuf>) -> Self {
        self.uncommitted_changes.borrow_mut().insert(path.into());
        self
    }

    pub fn with_unpushed_commits(self, path: impl Into<PathBuf>) -> Self {
        self.unpushed_commits.borrow_mut().insert(path.into());
        self
    }

    pub fn with_ignored(self, path: impl Into<PathBuf>) -> Self {
        self.ignored.borrow_mut().insert(path.into());
        self
    }

    pub fn with_status(self, path: impl Into<PathBuf>, status: GitStatus) -> Self {
        self.status_map.borrow_mut().insert(path.into(), status);
        self
    }

    /// Configure the mock to return an error when removing the specified worktree path.
    pub fn with_remove_error(self, path: impl Into<PathBuf>) -> Self {
        self.remove_error_paths.borrow_mut().insert(path.into());
        self
    }

    /// Get the worktrees that were created
    pub fn created_worktrees(&self) -> Vec<(PathBuf, String)> {
        self.worktrees.borrow().clone()
    }

    /// Get the worktrees that were removed
    pub fn removed_worktrees(&self) -> Vec<PathBuf> {
        self.removed_worktrees.borrow().clone()
    }
}

impl GitBackend for MockGitBackend {
    fn repo_root(&self) -> Result<PathBuf, GitError> {
        Ok(self.repo_root.clone())
    }

    fn list_worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        Ok(self
            .worktrees
            .borrow()
            .iter()
            .map(|(path, branch)| Worktree {
                path: path.clone(),
                branch: Some(branch.clone()),
            })
            .collect())
    }

    fn create_branch(&self, name: &str, _start_point: Option<&str>) -> Result<(), GitError> {
        let mut branches = self.branches.borrow_mut();
        if branches.contains(name) {
            return Err(GitError::BranchExists(name.to_string()));
        }
        branches.insert(name.to_string());
        Ok(())
    }

    fn branch_exists(&self, name: &str) -> Result<bool, GitError> {
        Ok(self.branches.borrow().contains(name))
    }

    fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError> {
        if path.exists() {
            return Err(GitError::WorktreeExists(path.display().to_string()));
        }
        // Create the worktree directory (mock simulates git worktree add)
        std::fs::create_dir_all(path)
            .map_err(|e| GitError::WorktreeExists(format!("Failed to create directory: {}", e)))?;
        self.worktrees
            .borrow_mut()
            .push((path.to_path_buf(), branch.to_string()));
        Ok(())
    }

    fn current_branch(&self) -> Result<String, GitError> {
        Ok(self.current_branch.clone())
    }

    fn default_branch(&self) -> Result<String, GitError> {
        Ok(self.default_branch.clone())
    }

    fn has_uncommitted_changes(&self, worktree_path: &Path) -> Result<bool, GitError> {
        Ok(self.uncommitted_changes.borrow().contains(worktree_path))
    }

    fn has_unpushed_commits(&self, worktree_path: &Path) -> Result<bool, GitError> {
        Ok(self.unpushed_commits.borrow().contains(worktree_path))
    }

    fn status(&self, path: &Path, _base_branch: Option<&str>) -> Result<GitStatus, GitError> {
        Ok(self
            .status_map
            .borrow()
            .get(path)
            .cloned()
            .unwrap_or(GitStatus {
                uncommitted: 0,
                unpushed: 0,
                lines_added: 0,
                lines_removed: 0,
            }))
    }

    fn remove_worktree(&self, worktree_path: &Path, _force: bool) -> Result<(), GitError> {
        if self.remove_error_paths.borrow().contains(worktree_path) {
            return Err(GitError::WorktreeError(format!(
                "Failed to remove worktree: {}",
                worktree_path.display()
            )));
        }
        self.removed_worktrees
            .borrow_mut()
            .push(worktree_path.to_path_buf());
        Ok(())
    }

    fn prune_worktrees(&self) -> Result<(), GitError> {
        Ok(())
    }

    fn ignored(&self, _worktree_path: &Path, paths: &[PathBuf]) -> Result<Vec<PathBuf>, GitError> {
        let ignored = self.ignored.borrow();
        Ok(paths
            .iter()
            .filter(|path| ignored.contains(*path))
            .cloned()
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mock_repo_root() {
        let mock = MockGitBackend::new(PathBuf::from("/test/repo"));
        assert_eq!(mock.repo_root().unwrap(), PathBuf::from("/test/repo"));
    }

    #[test]
    fn test_mock_branch_operations() {
        let mock = MockGitBackend::new(PathBuf::from("/test/repo"));

        assert!(!mock.branch_exists("feature").unwrap());

        mock.create_branch("feature", None).unwrap();
        assert!(mock.branch_exists("feature").unwrap());

        // Creating same branch again should fail
        assert!(mock.create_branch("feature", None).is_err());
    }

    #[test]
    fn test_mock_with_existing_branch() {
        let mock = MockGitBackend::new(PathBuf::from("/test/repo")).with_branch("existing");

        assert!(mock.branch_exists("existing").unwrap());
    }

    #[test]
    fn test_mock_current_branch() {
        let mock =
            MockGitBackend::new(PathBuf::from("/test/repo")).with_current_branch("feat/test");

        assert_eq!(mock.current_branch().unwrap(), "feat/test");
    }

    #[test]
    fn test_mock_worktree_tracking() {
        let dir = tempfile::tempdir().unwrap();
        let mock = MockGitBackend::new(dir.path().join("repo"));

        let wt1 = dir.path().join("worktree1");
        let wt2 = dir.path().join("worktree2");

        mock.add_worktree(&wt1, "branch1").unwrap();
        mock.add_worktree(&wt2, "branch2").unwrap();

        let worktrees = mock.created_worktrees();
        assert_eq!(worktrees.len(), 2);
        assert_eq!(worktrees[0], (wt1, "branch1".to_string()));
        assert_eq!(worktrees[1], (wt2, "branch2".to_string()));
    }
}
