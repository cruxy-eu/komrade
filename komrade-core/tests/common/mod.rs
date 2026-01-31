//! Test helpers for integration tests.

use komrade_core::Client;
use komrade_core::config::{BranchConfig, Config, WorktreeConfig};
use komrade_core::git::GitoxideBackend;
use komrade_core::session::Registry;
use komrade_tmux::{MockTmuxBackend, TmuxBackend};
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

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
    pub fn client(&self, registry_dir: &Path) -> TestClientBuilder {
        TestClientBuilder::new(self, registry_dir)
    }
}

/// Builder for creating test clients.
pub struct TestClientBuilder<'a> {
    repo: &'a TempRepo,
    registry_dir: PathBuf,
    branch_config: BranchConfig,
}

impl<'a> TestClientBuilder<'a> {
    fn new(repo: &'a TempRepo, registry_dir: &Path) -> Self {
        Self {
            repo,
            registry_dir: registry_dir.to_path_buf(),
            branch_config: BranchConfig::default(),
        }
    }

    pub fn branch_config(mut self, config: BranchConfig) -> Self {
        self.branch_config = config;
        self
    }

    pub fn build(self) -> Client {
        let config = Config {
            branch: self.branch_config,
            worktree: WorktreeConfig::new()
                .with_default_target(self.repo.worktrees_dir.to_string_lossy().to_string()),
            ..Config::default()
        };

        let git = GitoxideBackend::open(
            Some(&self.repo.path),
            komrade_core::config::GitConfig::default(),
        )
        .expect("Failed to open git backend");
        let tmux = MockTmuxBackend::new();
        let registry = Registry::with_path(self.registry_dir).expect("Failed to create registry");

        Client::from_config(config)
            .expect("Failed to create client")
            .with_git_backend(git)
            .with_tmux_backend(MockTmuxBackend::new())
            .with_registry(registry)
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
