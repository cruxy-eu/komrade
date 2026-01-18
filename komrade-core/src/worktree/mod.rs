//! Worktree management - git operations for creating and managing worktrees.

mod copy;
mod origin;

pub use copy::{copy_files, CopyError};
pub use origin::{relative_path, OriginError, WorktreeOrigin};

use crate::config::WorktreeConfig;
use crate::git::{GitBackend, GitError};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum WorktreeError {
    #[error("Git error: {0}")]
    GitError(#[from] GitError),
    #[error("Parent directory does not exist: {0}")]
    ParentNotFound(String),
    #[error("Copy error: {0}")]
    CopyError(#[from] CopyError),
}

/// Options for creating a new worktree.
pub struct WorktreeOptions<'a> {
    /// The branch name for the worktree
    pub branch_name: &'a str,
    /// The directory name for the worktree
    pub dir_name: &'a str,
    /// Worktree configuration
    pub config: Option<&'a WorktreeConfig>,
    /// Directory where the config file is located
    pub config_dir: Option<&'a Path>,
    /// Current worktree path (for sibling placement and file copying)
    pub current_worktree: Option<&'a Path>,
    /// Source branch (for origin tracking)
    pub source_branch: Option<&'a str>,
}

/// Result of worktree creation.
#[derive(Debug, Clone)]
pub struct WorktreeResult {
    /// Path to the created worktree directory
    pub path: PathBuf,
    /// Branch name checked out in the worktree
    pub branch: String,
    /// Source branch (if created from another branch)
    pub source_branch: Option<String>,
    /// Relative path to source worktree (for origin tracking)
    pub source_worktree_relative: Option<String>,
}

/// Manages git worktree operations.
///
/// This struct handles:
/// - Creating git worktrees
/// - Branch creation if needed
/// - File copying from source worktree
///
/// Note: This does NOT create Session objects or write origin files.
/// Use `SessionService` and the application layer for that.
pub struct WorktreeManager<G: GitBackend> {
    git: G,
}

impl<G: GitBackend> WorktreeManager<G> {
    pub fn new(git: G) -> Self {
        Self { git }
    }

    /// Create a new git worktree.
    ///
    /// This method:
    /// 1. Resolves the target directory based on config rules
    /// 2. Creates the branch if it doesn't exist
    /// 3. Creates the git worktree
    /// 4. Copies files from source worktree if configured
    ///
    /// Returns `WorktreeResult` with path and branch info.
    /// Use `SessionService` to create and register the session.
    pub fn create(&self, opts: WorktreeOptions) -> Result<WorktreeResult, WorktreeError> {
        let repo_root = self.git.repo_root()?;

        // Determine target directory
        let target_dir = self.resolve_target_dir(&opts, &repo_root)?;
        let worktree_path = target_dir.join(opts.dir_name);

        // Create branch if needed
        if !self.git.branch_exists(opts.branch_name)? {
            self.git.create_branch(opts.branch_name, None)?;
        }

        // Create the worktree
        self.git.add_worktree(&worktree_path, opts.branch_name)?;

        // Copy files from source worktree if configured
        if let Some(current) = opts.current_worktree {
            if let Some(config) = opts.config {
                if !config.copy.include.is_empty() {
                    copy_files(current, &worktree_path, &config.copy)?;
                }
            }
        }

        // Calculate relative path to source worktree (for origin tracking)
        let source_worktree_relative = opts
            .current_worktree
            .and_then(|cw| relative_path(&worktree_path, cw));

        Ok(WorktreeResult {
            path: worktree_path,
            branch: opts.branch_name.to_string(),
            source_branch: opts.source_branch.map(|s| s.to_string()),
            source_worktree_relative,
        })
    }

    fn resolve_target_dir(
        &self,
        opts: &WorktreeOptions,
        repo_root: &Path,
    ) -> Result<PathBuf, WorktreeError> {
        // First check if current worktree has origin info → create as sibling
        if let Some(current) = opts.current_worktree {
            if let Ok(Some(_origin)) = WorktreeOrigin::read(current) {
                // Has origin info, create as sibling
                if let Some(parent) = current.parent() {
                    return Ok(parent.to_path_buf());
                }
            }
        }

        // Use config rules if available
        if let (Some(config), Some(dir)) = (opts.config, opts.config_dir) {
            return Ok(resolve_target_dir(config, opts.branch_name, dir));
        }

        // Fallback: parent of repo root
        repo_root
            .parent()
            .map(|p| p.to_path_buf())
            .ok_or_else(|| WorktreeError::ParentNotFound(repo_root.display().to_string()))
    }
}

/// Check if a branch name matches a pattern.
/// Patterns support:
/// - Exact match: "main" matches "main"
/// - Glob-style prefix: "feat/*" matches "feat/foo", "feat/bar/baz"
fn matches_pattern(branch: &str, pattern: &str) -> bool {
    if pattern.contains('*') {
        let prefix = pattern.trim_end_matches('*');
        branch.starts_with(prefix)
    } else {
        branch == pattern
    }
}

/// Resolve the target directory based on worktree config and current branch.
/// Returns the directory where the worktree should be created.
fn resolve_target_dir(config: &WorktreeConfig, current_branch: &str, config_dir: &Path) -> PathBuf {
    let target = config
        .rules
        .iter()
        .find(|r| matches_pattern(current_branch, &r.pattern))
        .map(|r| r.target.as_str())
        .unwrap_or(&config.default_target);

    expand_path(target, config_dir)
}

/// Expand a path:
/// - ~/... → home directory
/// - /... → absolute path
/// - ./... or ... → relative to base_dir
pub fn expand_path(target: &str, base_dir: &Path) -> PathBuf {
    if target.starts_with('~') {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        if target.len() > 1 {
            PathBuf::from(home).join(&target[2..])
        } else {
            PathBuf::from(home)
        }
    } else if target.starts_with('/') {
        PathBuf::from(target)
    } else {
        base_dir.join(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::MockGitBackend;
    use tempfile::tempdir;

    #[test]
    fn test_worktree_create_with_config() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let manager = WorktreeManager::new(mock);

        let config = WorktreeConfig::new()
            .with_default_target("..")
            .with_rule("feat/*", "./worktrees");

        let result = manager
            .create(WorktreeOptions {
                branch_name: "feat/login",
                dir_name: "feat-login",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_worktree: None,
                source_branch: None,
            })
            .unwrap();

        // Should resolve to config_dir + ./worktrees + dir_name
        assert_eq!(result.path, worktrees_dir.join("feat-login"));
        assert_eq!(result.branch, "feat/login");
    }

    #[test]
    fn test_worktree_create_without_config() {
        let dir = tempdir().unwrap();
        let repo_dir = dir.path().join("repo");
        std::fs::create_dir_all(&repo_dir).unwrap();

        let mock = MockGitBackend::new(repo_dir);
        let manager = WorktreeManager::new(mock);

        let result = manager
            .create(WorktreeOptions {
                branch_name: "feat/login",
                dir_name: "feat-login",
                config: None,
                config_dir: None,
                current_worktree: None,
                source_branch: None,
            })
            .unwrap();

        // Should fallback to parent of repo root
        assert_eq!(result.path, dir.path().join("feat-login"));
    }

    #[test]
    fn test_worktree_create_uses_default_target() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let manager = WorktreeManager::new(mock);

        let config = WorktreeConfig::new().with_default_target("./worktrees");

        let result = manager
            .create(WorktreeOptions {
                branch_name: "fix/bug",
                dir_name: "fix-bug",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_worktree: None,
                source_branch: None,
            })
            .unwrap();

        assert_eq!(result.path, worktrees_dir.join("fix-bug"));
    }

    #[test]
    fn test_worktree_create_with_source_branch() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let manager = WorktreeManager::new(mock);

        let config = WorktreeConfig::new().with_default_target("./worktrees");

        let result = manager
            .create(WorktreeOptions {
                branch_name: "feat/test",
                dir_name: "feat-test",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_worktree: None,
                source_branch: Some("main"),
            })
            .unwrap();

        assert_eq!(result.source_branch, Some("main".to_string()));
    }

    #[test]
    fn test_matches_pattern_exact() {
        assert!(matches_pattern("main", "main"));
        assert!(!matches_pattern("main", "master"));
        assert!(!matches_pattern("main-branch", "main"));
    }

    #[test]
    fn test_matches_pattern_glob() {
        assert!(matches_pattern("feat/foo", "feat/*"));
        assert!(matches_pattern("feat/bar/baz", "feat/*"));
        assert!(matches_pattern("feat/", "feat/*"));
        assert!(!matches_pattern("feature/foo", "feat/*"));
        assert!(!matches_pattern("fix/foo", "feat/*"));
    }

    #[test]
    fn test_matches_pattern_release() {
        assert!(matches_pattern("release/1.0", "release/*"));
        assert!(matches_pattern("release/2.0.0", "release/*"));
    }

    #[test]
    fn test_expand_path_home() {
        let config_dir = PathBuf::from("/some/dir");
        let result = expand_path("~/worktrees", &config_dir);
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        assert_eq!(result, PathBuf::from(home).join("worktrees"));
    }

    #[test]
    fn test_expand_path_absolute() {
        let config_dir = PathBuf::from("/some/dir");
        let result = expand_path("/absolute/path", &config_dir);
        assert_eq!(result, PathBuf::from("/absolute/path"));
    }

    #[test]
    fn test_expand_path_relative() {
        let config_dir = PathBuf::from("/home/user/projects");
        assert_eq!(
            expand_path("..", &config_dir),
            PathBuf::from("/home/user/projects/..")
        );
        assert_eq!(
            expand_path("./worktrees", &config_dir),
            PathBuf::from("/home/user/projects/./worktrees")
        );
        assert_eq!(
            expand_path("worktrees", &config_dir),
            PathBuf::from("/home/user/projects/worktrees")
        );
    }

    #[test]
    fn test_resolve_target_dir_with_matching_rule() {
        let config = WorktreeConfig::new()
            .with_default_target("..")
            .with_rule("main", "~/worktrees/main")
            .with_rule("feat/*", "./features");
        let config_dir = PathBuf::from("/home/user/project");

        // Matches first rule
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        assert_eq!(
            resolve_target_dir(&config, "main", &config_dir),
            PathBuf::from(home).join("worktrees/main")
        );

        // Matches second rule
        assert_eq!(
            resolve_target_dir(&config, "feat/login", &config_dir),
            PathBuf::from("/home/user/project/./features")
        );

        // No match, uses default
        assert_eq!(
            resolve_target_dir(&config, "fix/bug", &config_dir),
            PathBuf::from("/home/user/project/..")
        );
    }

    #[test]
    fn test_resolve_target_dir_first_match_wins() {
        let config = WorktreeConfig::new()
            .with_default_target("..")
            .with_rule("feat/*", "./first")
            .with_rule("feat/*", "./second");
        let config_dir = PathBuf::from("/project");

        assert_eq!(
            resolve_target_dir(&config, "feat/foo", &config_dir),
            PathBuf::from("/project/./first")
        );
    }

    #[test]
    fn test_worktree_create_copies_files() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        // Create a "current worktree" directory with files to copy
        let current_worktree = dir.path().join("current");
        std::fs::create_dir_all(&current_worktree).unwrap();
        std::fs::write(current_worktree.join(".envrc"), "export FOO=bar").unwrap();
        std::fs::write(current_worktree.join("README.md"), "# Readme").unwrap();
        std::fs::create_dir_all(current_worktree.join("config")).unwrap();
        std::fs::write(current_worktree.join("config/local.json"), "{}").unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let manager = WorktreeManager::new(mock);

        let config = WorktreeConfig::new()
            .with_default_target("./worktrees")
            .with_copy_include(".envrc")
            .with_copy_include("config/**");

        let result = manager
            .create(WorktreeOptions {
                branch_name: "feat/copy-test",
                dir_name: "feat-copy-test",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_worktree: Some(&current_worktree),
                source_branch: Some("main"),
            })
            .unwrap();

        // Verify files were copied
        assert!(result.path.join(".envrc").exists());
        assert!(result.path.join("config/local.json").exists());
        // README.md should not be copied (not in include patterns)
        assert!(!result.path.join("README.md").exists());

        // Verify content
        assert_eq!(
            std::fs::read_to_string(result.path.join(".envrc")).unwrap(),
            "export FOO=bar"
        );
    }

    #[test]
    fn test_worktree_create_copies_files_with_exclude() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        // Create a "current worktree" directory with files
        let current_worktree = dir.path().join("current");
        std::fs::create_dir_all(current_worktree.join("config")).unwrap();
        std::fs::write(current_worktree.join("config/settings.json"), "{}").unwrap();
        std::fs::write(current_worktree.join("config/secrets.json"), "secret!").unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let manager = WorktreeManager::new(mock);

        let config = WorktreeConfig::new()
            .with_default_target("./worktrees")
            .with_copy_include("config/**")
            .with_copy_exclude("**/secrets.json");

        let result = manager
            .create(WorktreeOptions {
                branch_name: "feat/exclude-test",
                dir_name: "feat-exclude-test",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_worktree: Some(&current_worktree),
                source_branch: Some("main"),
            })
            .unwrap();

        // settings.json should be copied
        assert!(result.path.join("config/settings.json").exists());
        // secrets.json should NOT be copied (excluded)
        assert!(!result.path.join("config/secrets.json").exists());
    }
}
