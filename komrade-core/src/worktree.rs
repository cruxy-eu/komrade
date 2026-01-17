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
}

pub struct WorktreeManager<G: GitBackend> {
    git: G,
}

impl<G: GitBackend> WorktreeManager<G> {
    pub fn new(git: G) -> Self {
        Self { git }
    }

    /// Create a worktree with target directory resolved from config.
    /// If config_dir is None, falls back to parent of repo root.
    pub fn create(
        &self,
        branch_name: &str,
        dir_name: &str,
        worktree_config: Option<&WorktreeConfig>,
        config_dir: Option<&Path>,
    ) -> Result<PathBuf, WorktreeError> {
        let repo_root = self.git.repo_root()?;

        let target_dir = match (worktree_config, config_dir) {
            (Some(config), Some(dir)) => resolve_target_dir(config, branch_name, dir),
            _ => {
                // Fallback: use parent of repo root
                repo_root
                    .parent()
                    .ok_or_else(|| WorktreeError::ParentNotFound(repo_root.display().to_string()))?
                    .to_path_buf()
            }
        };

        let worktree_path = target_dir.join(dir_name);

        if !self.git.branch_exists(branch_name)? {
            self.git.create_branch(branch_name, None)?;
        }

        self.git.add_worktree(&worktree_path, branch_name)?;

        Ok(worktree_path)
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

/// Expand a target path:
/// - ~/... → home directory
/// - /... → absolute path
/// - ./... or ... → relative to config_dir
fn expand_path(target: &str, config_dir: &Path) -> PathBuf {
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
        config_dir.join(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WorktreeRule;
    use crate::git::MockGitBackend;

    #[test]
    fn test_worktree_manager_create_with_config() {
        let mock = MockGitBackend::new(PathBuf::from("/test/repo"));
        let manager = WorktreeManager::new(mock);

        let config = WorktreeConfig {
            default_target: "..".to_string(),
            rules: vec![WorktreeRule {
                pattern: "feat/*".to_string(),
                target: "./worktrees".to_string(),
            }],
        };
        let config_dir = PathBuf::from("/projects");

        let result = manager
            .create("feat/login", "feat-login", Some(&config), Some(&config_dir))
            .unwrap();

        // Should resolve to config_dir + ./worktrees + dir_name
        assert_eq!(result, PathBuf::from("/projects/./worktrees/feat-login"));
    }

    #[test]
    fn test_worktree_manager_create_without_config() {
        let mock = MockGitBackend::new(PathBuf::from("/test/repo"));
        let manager = WorktreeManager::new(mock);

        let result = manager.create("feat/login", "feat-login", None, None).unwrap();

        // Should fallback to parent of repo root
        assert_eq!(result, PathBuf::from("/test/feat-login"));
    }

    #[test]
    fn test_worktree_manager_uses_default_target() {
        let mock = MockGitBackend::new(PathBuf::from("/test/repo"));
        let manager = WorktreeManager::new(mock);

        let config = WorktreeConfig {
            default_target: "~/worktrees".to_string(),
            rules: vec![], // No rules, will use default
        };
        let config_dir = PathBuf::from("/projects");
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());

        let result = manager
            .create("fix/bug", "fix-bug", Some(&config), Some(&config_dir))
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
        let config = WorktreeConfig {
            default_target: "..".to_string(),
            rules: vec![
                WorktreeRule {
                    pattern: "main".to_string(),
                    target: "~/worktrees/main".to_string(),
                },
                WorktreeRule {
                    pattern: "feat/*".to_string(),
                    target: "./features".to_string(),
                },
            ],
        };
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
        let config = WorktreeConfig {
            default_target: "..".to_string(),
            rules: vec![
                WorktreeRule {
                    pattern: "feat/*".to_string(),
                    target: "./first".to_string(),
                },
                WorktreeRule {
                    pattern: "feat/*".to_string(),
                    target: "./second".to_string(),
                },
            ],
        };
        let config_dir = PathBuf::from("/project");

        assert_eq!(
            resolve_target_dir(&config, "feat/foo", &config_dir),
            PathBuf::from("/project/./first")
        );
    }
}
