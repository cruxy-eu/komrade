//! Test helpers for integration tests.

// Each test binary compiles this module and uses a part of it.
#![allow(dead_code)]

use komrade_git::GitoxideBackend;
use komrade_machine::config::{BranchConfig, WorktreeConfig};
use komrade_machine::prelude::*;
use komrade_machine::worktree::WorktreeManager;
use komrade_pty::MockPtyBackend;
use komrade_session::{MemorySeat, MemorySessionStore};
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

pub struct TestContext {
    config: Config,
    git: Option<GitoxideBackend>,
    sessions: MemorySessionStore,
    pty: Option<MockPtyBackend>,
    seat: MemorySeat,
}

impl Context for TestContext {
    type Git = GitoxideBackend;
    type Sessions = MemorySessionStore;
    type Pty = MockPtyBackend;
    type Seat = MemorySeat;

    fn config(&self) -> &Config {
        &self.config
    }

    fn git(&self) -> Result<&GitoxideBackend, GitUnavailable> {
        self.git.as_ref().ok_or(GitUnavailable.into())
    }

    fn sessions(&self) -> &MemorySessionStore {
        &self.sessions
    }

    fn pty(&self) -> Option<&MockPtyBackend> {
        self.pty.as_ref()
    }

    fn seat(&self) -> &MemorySeat {
        &self.seat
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
    pty: Option<MockPtyBackend>,
    seat: MemorySeat,
    git_at: Option<PathBuf>,
}

impl<'a> TestClientBuilder<'a> {
    fn new(repo: &'a TempRepo) -> Self {
        Self {
            repo,
            branch_config: BranchConfig::default(),
            pty: Some(MockPtyBackend::new()),
            seat: MemorySeat::outside(),
            git_at: None,
        }
    }

    pub fn branch_config(mut self, config: BranchConfig) -> Self {
        self.branch_config = config;
        self
    }

    /// Open git at `dir` instead of the repository, as the CLI does when
    /// it runs from there.
    pub fn git_at(mut self, dir: &Path) -> Self {
        self.git_at = Some(dir.to_path_buf());
        self
    }

    pub fn without_pty(mut self) -> Self {
        self.pty = None;
        self
    }

    pub fn pty(mut self, pty: MockPtyBackend) -> Self {
        self.pty = Some(pty);
        self
    }

    pub fn seat(mut self, seat: MemorySeat) -> Self {
        self.seat = seat;
        self
    }

    pub fn build(self) -> Client<TestContext> {
        let config = Config {
            branch: self.branch_config,
            worktree: WorktreeConfig::new()
                .with_default_target(self.repo.worktrees_dir.to_string_lossy().to_string()),
            ..Config::default()
        };

        let git_dir = self.git_at.unwrap_or_else(|| self.repo.path.clone());
        let git = GitoxideBackend::open(Some(&git_dir), std::collections::HashMap::new())
            .expect("Failed to open git backend");

        let context = TestContext {
            config,
            git: Some(git),
            sessions: MemorySessionStore::new(),
            pty: self.pty,
            seat: self.seat,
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
