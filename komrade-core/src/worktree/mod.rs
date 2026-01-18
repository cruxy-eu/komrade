mod origin;

pub use origin::WorktreeOrigin;

use crate::config::WorktreeConfig;
use crate::git::{GitBackend, GitError};
use origin::{relative_path, OriginError};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum WorktreeError {
    #[error("Git error: {0}")]
    GitError(#[from] GitError),
    #[error("Parent directory does not exist: {0}")]
    ParentNotFound(String),
    #[error("Origin error: {0}")]
    OriginError(#[from] OriginError),
}

/// Options for starting a new session
pub struct StartOptions<'a> {
    /// The branch name for the new session
    pub branch_name: &'a str,
    /// The directory name for the session
    pub dir_name: &'a str,
    /// Worktree configuration
    pub config: Option<&'a WorktreeConfig>,
    /// Directory where the config file is located
    pub config_dir: Option<&'a Path>,
    /// Current session path (for sibling placement)
    pub current_session: Option<&'a Path>,
    /// Current branch (source branch for the new session)
    pub source_branch: Option<&'a str>,
}

pub struct SessionManager<G: GitBackend> {
    git: G,
}

impl<G: GitBackend> SessionManager<G> {
    pub fn new(git: G) -> Self {
        Self { git }
    }

    /// Start a new session (creates a git worktree)
    pub fn start(&self, opts: StartOptions) -> Result<PathBuf, WorktreeError> {
        let repo_root = self.git.repo_root()?;

        // Determine target directory:
        // 1. If current session has origin info, create as sibling
        // 2. Otherwise use config rules
        // 3. Fall back to parent of repo root
        let target_dir = self.resolve_target_dir(&opts, &repo_root)?;

        let session_path = target_dir.join(opts.dir_name);

        if !self.git.branch_exists(opts.branch_name)? {
            self.git.create_branch(opts.branch_name, None)?;
        }

        self.git.add_worktree(&session_path, opts.branch_name)?;

        // Write origin file
        if let Some(source_branch) = opts.source_branch {
            let from_worktree = opts
                .current_session
                .and_then(|cw| relative_path(&session_path, cw));

            let origin = WorktreeOrigin::new(source_branch, from_worktree);
            origin.write(&session_path)?;
        }

        Ok(session_path)
    }

    fn resolve_target_dir(
        &self,
        opts: &StartOptions,
        repo_root: &Path,
    ) -> Result<PathBuf, WorktreeError> {
        // First check if current session has origin info → create as sibling
        if let Some(current) = opts.current_session {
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

    #[test]
    fn test_session_start_with_config() {
        let mock = MockGitBackend::new(PathBuf::from("/test/repo"));
        let manager = SessionManager::new(mock);

        let config = WorktreeConfig::new()
            .with_default_target("..")
            .with_rule("feat/*", "./worktrees");
        let config_dir = PathBuf::from("/projects");

        let result = manager
            .start(StartOptions {
                branch_name: "feat/login",
                dir_name: "feat-login",
                config: Some(&config),
                config_dir: Some(&config_dir),
                current_session: None,
                source_branch: None,
            })
            .unwrap();

        // Should resolve to config_dir + ./worktrees + dir_name
        assert_eq!(result, PathBuf::from("/projects/./worktrees/feat-login"));
    }

    #[test]
    fn test_session_start_without_config() {
        let mock = MockGitBackend::new(PathBuf::from("/test/repo"));
        let manager = SessionManager::new(mock);

        let result = manager
            .start(StartOptions {
                branch_name: "feat/login",
                dir_name: "feat-login",
                config: None,
                config_dir: None,
                current_session: None,
                source_branch: None,
            })
            .unwrap();

        // Should fallback to parent of repo root
        assert_eq!(result, PathBuf::from("/test/feat-login"));
    }

    #[test]
    fn test_session_start_uses_default_target() {
        let mock = MockGitBackend::new(PathBuf::from("/test/repo"));
        let manager = SessionManager::new(mock);

        let config = WorktreeConfig::new().with_default_target("~/worktrees");
        let config_dir = PathBuf::from("/projects");
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());

        let result = manager
            .start(StartOptions {
                branch_name: "fix/bug",
                dir_name: "fix-bug",
                config: Some(&config),
                config_dir: Some(&config_dir),
                current_session: None,
                source_branch: None,
            })
            .unwrap();

        assert_eq!(result, PathBuf::from(home).join("worktrees/fix-bug"));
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
}
