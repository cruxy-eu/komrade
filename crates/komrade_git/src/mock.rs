use crate::mock_clone::{MockClones, MockFetch, MockGitClone};
use crate::{
    Access, BranchHead, BranchHeadsError, CommitInfo, GitBackend, GitCloneError, GitError,
    GitStatus, Worktree,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A mock git backend for testing purposes.
#[derive(Debug, Default)]
pub struct MockGitBackend {
    repo_root: PathBuf,
    branches: Mutex<HashSet<String>>,
    worktrees: Mutex<Vec<(PathBuf, String)>>,
    current_branch: String,
    default_branch: String,
    uncommitted_changes: Mutex<HashSet<PathBuf>>,
    unpushed_commits: Mutex<HashSet<PathBuf>>,
    removed_worktrees: Mutex<Vec<PathBuf>>,
    remove_error_paths: Mutex<HashSet<PathBuf>>,
    status_map: Mutex<HashMap<PathBuf, GitStatus>>,
    ignored: Mutex<HashSet<PathBuf>>,
    clones: Arc<Mutex<MockClones>>,
    branch_heads: Mutex<Vec<BranchHead>>,
}

/// What a mutex holds. A test that panicked while it held it left nothing that the next one reads.
pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl MockGitBackend {
    pub fn new(repo_root: PathBuf) -> Self {
        Self {
            repo_root,
            branches: Mutex::new(HashSet::new()),
            worktrees: Mutex::new(Vec::new()),
            current_branch: "main".to_string(),
            default_branch: "main".to_string(),
            uncommitted_changes: Mutex::new(HashSet::new()),
            unpushed_commits: Mutex::new(HashSet::new()),
            removed_worktrees: Mutex::new(Vec::new()),
            remove_error_paths: Mutex::new(HashSet::new()),
            status_map: Mutex::new(HashMap::new()),
            ignored: Mutex::new(HashSet::new()),
            clones: Arc::default(),
            branch_heads: Mutex::default(),
        }
    }

    /// A repository at `address` that a clone fetches from: its refs in full, each with the commit it is at.
    /// A fetch from an address that was not named finds nothing there.
    pub fn with_remote(self, address: &str, refs: &[(&str, &str)]) -> Self {
        let refs = refs
            .iter()
            .map(|(reference, commit)| ((*reference).to_owned(), (*commit).to_owned()))
            .collect();
        locked(&self.clones)
            .remotes
            .insert(address.to_owned(), refs);
        self
    }

    /// The commit at which the histories of `one` and `other` meet, in every clone.
    /// A clone that holds both holds it too. Two commits of which nothing is told share no history.
    pub fn with_merge_base(self, one: &str, other: &str, base: &str) -> Self {
        locked(&self.clones)
            .merge_bases
            .push((one.to_owned(), other.to_owned(), base.to_owned()));
        self
    }

    /// What every clone reads from `base` to `head`: the commits, and the patch.
    pub fn with_diff(self, base: &str, head: &str, commits: Vec<CommitInfo>, patch: &str) -> Self {
        locked(&self.clones).diffs.insert(
            (base.to_owned(), head.to_owned()),
            (commits, patch.to_owned()),
        );
        self
    }

    /// Every fetch that a clone of this backend made, in the order they were made.
    pub fn fetches(&self) -> Vec<MockFetch> {
        locked(&self.clones).fetches.clone()
    }

    pub fn with_current_branch(mut self, branch: &str) -> Self {
        self.current_branch = branch.to_string();
        self
    }

    pub fn with_default_branch(mut self, branch: &str) -> Self {
        self.default_branch = branch.to_string();
        self
    }

    /// A local branch at `commit`, which was committed at `committed_at`, in seconds since the Unix epoch:
    /// what [`branch_heads`](GitBackend::branch_heads) lists.
    pub fn with_branch_head(self, branch: &str, commit: &str, committed_at: i64) -> Self {
        locked(&self.branch_heads).push(BranchHead {
            branch: branch.to_owned(),
            commit: commit.to_owned(),
            committed_at,
        });
        self
    }

    pub fn with_branch(self, branch: &str) -> Self {
        locked(&self.branches).insert(branch.to_string());
        self
    }

    pub fn with_uncommitted_changes(self, path: impl Into<PathBuf>) -> Self {
        locked(&self.uncommitted_changes).insert(path.into());
        self
    }

    pub fn with_unpushed_commits(self, path: impl Into<PathBuf>) -> Self {
        locked(&self.unpushed_commits).insert(path.into());
        self
    }

    pub fn with_ignored(self, path: impl Into<PathBuf>) -> Self {
        locked(&self.ignored).insert(path.into());
        self
    }

    pub fn with_status(self, path: impl Into<PathBuf>, status: GitStatus) -> Self {
        locked(&self.status_map).insert(path.into(), status);
        self
    }

    /// Configure the mock to return an error when removing the specified worktree path.
    pub fn with_remove_error(self, path: impl Into<PathBuf>) -> Self {
        locked(&self.remove_error_paths).insert(path.into());
        self
    }

    /// Get the worktrees that were created
    pub fn created_worktrees(&self) -> Vec<(PathBuf, String)> {
        locked(&self.worktrees).clone()
    }

    /// Get the worktrees that were removed
    pub fn removed_worktrees(&self) -> Vec<PathBuf> {
        locked(&self.removed_worktrees).clone()
    }
}

impl GitBackend for MockGitBackend {
    type Clone = MockGitClone;

    fn open_clone(&self, path: &Path, access: Access) -> exn::Result<MockGitClone, GitCloneError> {
        Ok(MockGitClone::new(
            path.to_owned(),
            access,
            Arc::clone(&self.clones),
        ))
    }

    fn repo_root(&self) -> Result<PathBuf, GitError> {
        Ok(self.repo_root.clone())
    }

    fn list_worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        Ok(locked(&self.worktrees)
            .iter()
            .map(|(path, branch)| Worktree {
                path: path.clone(),
                branch: Some(branch.clone()),
            })
            .collect())
    }

    fn create_branch(&self, name: &str, _start_point: Option<&str>) -> Result<(), GitError> {
        let mut branches = locked(&self.branches);
        if branches.contains(name) {
            return Err(GitError::BranchExists(name.to_string()));
        }
        branches.insert(name.to_string());
        Ok(())
    }

    fn branch_exists(&self, name: &str) -> Result<bool, GitError> {
        Ok(locked(&self.branches).contains(name))
    }

    fn add_worktree(&self, path: &Path, branch: &str) -> Result<(), GitError> {
        if path.exists() {
            return Err(GitError::WorktreeExists(path.display().to_string()));
        }
        // Create the worktree directory (mock simulates git worktree add)
        std::fs::create_dir_all(path)
            .map_err(|e| GitError::WorktreeExists(format!("Failed to create directory: {}", e)))?;
        locked(&self.worktrees).push((path.to_path_buf(), branch.to_string()));
        Ok(())
    }

    fn current_branch(&self) -> Result<String, GitError> {
        Ok(self.current_branch.clone())
    }

    fn default_branch(&self) -> Result<String, GitError> {
        Ok(self.default_branch.clone())
    }

    fn has_uncommitted_changes(&self, worktree_path: &Path) -> Result<bool, GitError> {
        Ok(locked(&self.uncommitted_changes).contains(worktree_path))
    }

    fn has_unpushed_commits(&self, worktree_path: &Path) -> Result<bool, GitError> {
        Ok(locked(&self.unpushed_commits).contains(worktree_path))
    }

    fn status(&self, path: &Path, _base_branch: Option<&str>) -> Result<GitStatus, GitError> {
        Ok(locked(&self.status_map)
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
        if locked(&self.remove_error_paths).contains(worktree_path) {
            return Err(GitError::WorktreeError(format!(
                "Failed to remove worktree: {}",
                worktree_path.display()
            )));
        }
        locked(&self.removed_worktrees).push(worktree_path.to_path_buf());
        Ok(())
    }

    fn prune_worktrees(&self) -> Result<(), GitError> {
        Ok(())
    }

    fn ignored(&self, _worktree_path: &Path, paths: &[PathBuf]) -> Result<Vec<PathBuf>, GitError> {
        let ignored = locked(&self.ignored);
        Ok(paths
            .iter()
            .filter(|path| ignored.contains(*path))
            .cloned()
            .collect())
    }

    fn branch_heads(&self) -> exn::Result<Vec<BranchHead>, BranchHeadsError> {
        Ok(locked(&self.branch_heads).clone())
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

    const MAIN: &str = "1111111111111111111111111111111111111111";
    const HEAD: &str = "2222222222222222222222222222222222222222";

    fn fetched(remote: &str, local: Option<&str>) -> crate::FetchRef {
        crate::FetchRef {
            remote: remote.to_owned(),
            local: local.map(str::to_owned),
        }
    }

    #[test]
    fn a_mock_clone_holds_what_it_fetched_and_writes_each_fetch_down() {
        use crate::GitClone;

        let mock = MockGitBackend::new(PathBuf::from("/test/repo"))
            .with_remote(
                "forge:widgets",
                &[("refs/heads/main", MAIN), ("refs/pull/7/head", HEAD)],
            )
            .with_merge_base(HEAD, MAIN, MAIN);
        let path = PathBuf::from("/clones/widgets.git");
        let clone = mock.open_clone(&path, Access::User).expect("a clone");
        assert_eq!(clone.commit(HEAD).expect("asked"), None);
        let refs = [
            fetched("refs/heads/main", Some("refs/komrade/main")),
            fetched("refs/pull/7/head", None),
        ];

        clone.fetch("forge:widgets", &refs).expect("fetched");
        clone.keep(HEAD, "refs/komrade/head").expect("kept");

        let again = mock.open_clone(&path, Access::User).expect("a clone");
        assert_eq!(
            again.commit("refs/komrade/main").expect("asked").as_deref(),
            Some(MAIN)
        );
        assert_eq!(
            again.commit("refs/komrade/head").expect("asked").as_deref(),
            Some(HEAD)
        );
        assert_eq!(
            again.merge_base(HEAD, MAIN).expect("asked").as_deref(),
            Some(MAIN)
        );
        assert_eq!(
            mock.fetches(),
            [MockFetch {
                path,
                address: "forge:widgets".to_owned(),
                refs: refs.to_vec(),
            }]
        );
    }

    #[test]
    fn a_mock_clone_fails_a_fetch_as_a_clone_on_disk_does() {
        use crate::{FetchError, GitClone, OwnAccess};

        let mock = MockGitBackend::new(PathBuf::from("/test/repo"))
            .with_remote("forge:widgets", &[("refs/heads/main", MAIN)]);
        let path = PathBuf::from("/clones/widgets.git");
        let clone = mock.open_clone(&path, Access::User).expect("a clone");
        let main = [fetched("refs/heads/main", None)];

        let nowhere = clone.fetch("forge:gadgets", &main).expect_err("nowhere");
        let no_ref = clone
            .fetch("forge:widgets", &[fetched("refs/pull/9/head", None)])
            .expect_err("no such ref");
        let no_access = mock
            .open_clone(&path, Access::Own(OwnAccess::NotConfigured))
            .expect("a clone")
            .fetch("forge:widgets", &main)
            .expect_err("no access");

        assert!(matches!(*nowhere, FetchError::Unreachable { .. }));
        assert!(matches!(*no_ref, FetchError::RefNotFound { .. }));
        assert!(matches!(*no_access, FetchError::NotConfigured { .. }));
    }
}
