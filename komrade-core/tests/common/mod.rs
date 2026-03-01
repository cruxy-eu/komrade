//! Test helpers for integration tests.

use komrade_core::config::{BranchConfig, TmuxConfig, WorktreeConfig};
use komrade_core::prelude::*;
use komrade_core::window::SessionWindows;
use komrade_core::worktree::WorktreeManager;
use komrade_git::GitoxideBackend;
use komrade_pty::MockPtyBackend;
use komrade_tmux::MockWindows;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use tempfile::TempDir;

pub struct MockRegistry {
    sessions: Mutex<Vec<Session>>,
}

impl MockRegistry {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(Vec::new()),
        }
    }
}

impl SessionStore for MockRegistry {
    fn save(&self, session: &Session) -> Result<(), RegistryError> {
        let mut sessions = self.sessions.lock().unwrap();
        // Update if exists, otherwise insert
        if let Some(existing) = sessions.iter_mut().find(|s| s.id == session.id) {
            *existing = session.clone();
        } else {
            sessions.push(session.clone());
        }
        Ok(())
    }

    fn list(&self, opts: ListOpts) -> Result<Vec<Session>, RegistryError> {
        let sessions = self.sessions.lock().unwrap();
        let mut result: Vec<_> = sessions
            .iter()
            .filter(|s| opts.include_stale || !s.is_stale())
            .cloned()
            .collect();
        result.sort_by_key(|s| std::cmp::Reverse(s.created_at));
        Ok(result)
    }

    fn get(&self, id: impl AsRef<str>) -> Result<Option<Session>, RegistryError> {
        let sessions = self.sessions.lock().unwrap();
        Ok(sessions
            .iter()
            .find(|s| s.id.as_str() == id.as_ref())
            .cloned())
    }

    fn find(&self, query: &str) -> Result<Vec<Session>, RegistryError> {
        let sessions = self.list(ListOpts::new())?;
        Ok(sessions.find_matches(query).into_iter().cloned().collect())
    }

    fn find_one(&self, query: &str) -> Result<Session, RegistryError> {
        let matches = self.find(query)?;
        match &matches[..] {
            [] => bail!(RegistryError::NotFound(query.to_string())),
            [session] => Ok(session.clone()),
            _ => bail!(RegistryError::Ambiguous(query.to_string(), matches)),
        }
    }

    fn remove(&self, id: impl AsRef<str>) -> Result<(), RegistryError> {
        let mut sessions = self.sessions.lock().unwrap();
        sessions.retain(|s| s.id.as_str() != id.as_ref());
        Ok(())
    }

    fn tree(&self) -> Result<SessionTree, RegistryError> {
        let sessions = self.list(ListOpts::new())?;
        Ok(SessionTree::build(sessions))
    }
}

pub struct TestContext {
    config: Config,
    git: Option<GitoxideBackend>,
    sessions: MockRegistry,
    windows: Option<SessionWindows<MockWindows>>,
    pty: Option<MockPtyBackend>,
}

impl Context for TestContext {
    type Git = GitoxideBackend;
    type Sessions = MockRegistry;
    type Windows = MockWindows;
    type Pty = MockPtyBackend;

    fn config(&self) -> &Config {
        &self.config
    }

    fn git(&self) -> Result<&GitoxideBackend, GitUnavailable> {
        self.git.as_ref().ok_or(GitUnavailable.into())
    }

    fn sessions(&self) -> &MockRegistry {
        &self.sessions
    }

    fn windows(&self) -> Option<&SessionWindows<MockWindows>> {
        self.windows.as_ref()
    }

    fn pty(&self) -> Option<&MockPtyBackend> {
        self.pty.as_ref()
    }

    fn worktrees(&self) -> Result<WorktreeManager<'_, &GitoxideBackend>, WorktreesUnavailable> {
        let git = self.git().or_raise(|| WorktreesUnavailable)?;
        Ok(WorktreeManager::new(
            git,
            &self.config.worktree,
            &self.config.branch,
            self.config.config_dir.as_deref(),
        ))
    }
}

/// A temporary git repository for testing.
///
/// Creates a real git repository with an initial commit (required for worktrees).
/// Automatically cleans up when dropped.
pub struct TempRepo {
    /// The temporary directory containing the repository and worktrees.
    _temp_dir: TempDir,
    /// Path to the repository root.
    pub path: PathBuf,
    /// Path to the worktrees directory (sibling to repo).
    pub worktrees_dir: PathBuf,
}

impl TempRepo {
    /// Create a new temporary git repository.
    pub fn new() -> Self {
        let temp_dir = TempDir::new().expect("Failed to create temp directory");
        let base = temp_dir.path();

        let repo_path = base.join("repo");
        let worktrees_dir = base.join("worktrees");
        std::fs::create_dir_all(&repo_path).expect("Failed to create repo directory");
        std::fs::create_dir_all(&worktrees_dir).expect("Failed to create worktrees directory");

        run_git(&repo_path, &["init"]);
        run_git(&repo_path, &["config", "user.email", "test@example.com"]);
        run_git(&repo_path, &["config", "user.name", "Test User"]);

        let readme = repo_path.join("README.md");
        std::fs::write(&readme, "# Test Repository\n").expect("Failed to write README");
        run_git(&repo_path, &["add", "README.md"]);
        run_git(&repo_path, &["commit", "-m", "Initial commit"]);

        Self {
            _temp_dir: temp_dir,
            path: repo_path,
            worktrees_dir,
        }
    }

    /// Check if a branch exists in this repository.
    pub fn branch_exists(&self, branch: &str) -> bool {
        let output = Command::new("git")
            .args(["branch", "--list", branch])
            .current_dir(&self.path)
            .output()
            .expect("Failed to run git branch");

        !output.stdout.is_empty()
    }

    /// List all worktrees in this repository.
    pub fn list_worktrees(&self) -> Vec<PathBuf> {
        let output = Command::new("git")
            .args(["worktree", "list", "--porcelain"])
            .current_dir(&self.path)
            .output()
            .expect("Failed to run git worktree list");

        let stdout = String::from_utf8_lossy(&output.stdout);
        stdout
            .lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .map(PathBuf::from)
            .collect()
    }

    /// Create a client builder for this repository.
    pub fn client(&self) -> TestClientBuilder<'_> {
        TestClientBuilder::new(self)
    }
}

/// Builder for creating test clients.
pub struct TestClientBuilder<'a> {
    repo: &'a TempRepo,
    branch_config: BranchConfig,
    windows: bool,
    pty: bool,
}

impl<'a> TestClientBuilder<'a> {
    fn new(repo: &'a TempRepo) -> Self {
        Self {
            repo,
            branch_config: BranchConfig::default(),
            windows: true,
            pty: true,
        }
    }

    pub fn branch_config(mut self, config: BranchConfig) -> Self {
        self.branch_config = config;
        self
    }

    pub fn without_windows(mut self) -> Self {
        self.windows = false;
        self
    }

    pub fn without_pty(mut self) -> Self {
        self.pty = false;
        self
    }

    pub fn build(self) -> Client<TestContext> {
        let config = Config {
            branch: self.branch_config,
            worktree: WorktreeConfig::new()
                .with_default_target(self.repo.worktrees_dir.to_string_lossy().to_string()),
            ..Config::default()
        };

        let git = GitoxideBackend::open(Some(&self.repo.path), std::collections::HashMap::new())
            .expect("Failed to open git backend");

        let windows = if self.windows {
            Some(SessionWindows::new(
                MockWindows::new(),
                TmuxConfig::default(),
            ))
        } else {
            None
        };

        let pty = if self.pty {
            Some(MockPtyBackend::new())
        } else {
            None
        };

        let context = TestContext {
            config,
            git: Some(git),
            sessions: MockRegistry::new(),
            windows,
            pty,
        };

        Client::new(context)
    }
}

fn run_git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run git {:?}: {}", args, e));

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        panic!("git {:?} failed: {}", args, stderr);
    }
}
