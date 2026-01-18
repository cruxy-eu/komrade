mod copy;
mod origin;

pub use copy::{copy_files, CopyError};
pub use origin::{OriginError, WorktreeOrigin};

use crate::config::WorktreeConfig;
use crate::git::{GitBackend, GitError};
use crate::session::Session;
use origin::relative_path;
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
    #[error("Copy error: {0}")]
    CopyError(#[from] CopyError),
}

/// Options for starting a new session
pub struct StartOptions<'a> {
    /// The branch name for the new session
    pub branch_name: &'a str,
    /// The directory name for the session
    pub dir_name: &'a str,
    /// The original prompt/description for this session
    pub prompt: &'a str,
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
    ///
    /// Returns the created Session which should be registered with the Registry.
    pub fn start(&self, opts: StartOptions) -> Result<Session, WorktreeError> {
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

        // Copy files from source worktree if configured
        if let Some(current) = opts.current_session {
            if let Some(config) = opts.config {
                if !config.copy.include.is_empty() {
                    copy_files(current, &session_path, &config.copy)?;
                }
            }
        }

        // Create the session
        let session = Session::new(
            session_path.clone(),
            opts.branch_name.to_string(),
            opts.prompt.to_string(),
        );

        // Write origin file with session ID
        if let Some(source_branch) = opts.source_branch {
            let from_worktree = opts
                .current_session
                .and_then(|cw| relative_path(&session_path, cw));

            let origin = WorktreeOrigin::new(&session.id, source_branch, from_worktree);
            origin.write(&session_path)?;
        } else {
            // Always write the origin file to store the session ID
            let origin = WorktreeOrigin::new(&session.id, opts.branch_name, None);
            origin.write(&session_path)?;
        }

        Ok(session)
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
    use tempfile::tempdir;

    #[test]
    fn test_session_start_with_config() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let manager = SessionManager::new(mock);

        let config = WorktreeConfig::new()
            .with_default_target("..")
            .with_rule("feat/*", "./worktrees");

        let session = manager
            .start(StartOptions {
                branch_name: "feat/login",
                dir_name: "feat-login",
                prompt: "add login feature",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_session: None,
                source_branch: None,
            })
            .unwrap();

        // Should resolve to config_dir + ./worktrees + dir_name
        assert_eq!(session.path, worktrees_dir.join("feat-login"));
        assert_eq!(session.branch, "feat/login");
        assert_eq!(session.prompt, "add login feature");
        assert_eq!(session.id.len(), 26); // ULID length

        // Verify origin file was written
        let origin_file = session.path.join(".komrade.local.toml");
        assert!(origin_file.exists());
    }

    #[test]
    fn test_session_start_without_config() {
        let dir = tempdir().unwrap();
        let repo_dir = dir.path().join("repo");
        std::fs::create_dir_all(&repo_dir).unwrap();

        let mock = MockGitBackend::new(repo_dir);
        let manager = SessionManager::new(mock);

        let session = manager
            .start(StartOptions {
                branch_name: "feat/login",
                dir_name: "feat-login",
                prompt: "add login",
                config: None,
                config_dir: None,
                current_session: None,
                source_branch: None,
            })
            .unwrap();

        // Should fallback to parent of repo root
        assert_eq!(session.path, dir.path().join("feat-login"));
    }

    #[test]
    fn test_session_start_uses_default_target() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let manager = SessionManager::new(mock);

        let config = WorktreeConfig::new().with_default_target("./worktrees");

        let session = manager
            .start(StartOptions {
                branch_name: "fix/bug",
                dir_name: "fix-bug",
                prompt: "fix the bug",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_session: None,
                source_branch: None,
            })
            .unwrap();

        assert_eq!(session.path, worktrees_dir.join("fix-bug"));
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
    fn test_session_start_copies_files() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        // Create a "current session" directory with files to copy
        let current_session = dir.path().join("current");
        std::fs::create_dir_all(&current_session).unwrap();
        std::fs::write(current_session.join(".envrc"), "export FOO=bar").unwrap();
        std::fs::write(current_session.join("README.md"), "# Readme").unwrap();
        std::fs::create_dir_all(current_session.join("config")).unwrap();
        std::fs::write(current_session.join("config/local.json"), "{}").unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let manager = SessionManager::new(mock);

        let config = WorktreeConfig::new()
            .with_default_target("./worktrees")
            .with_copy_include(".envrc")
            .with_copy_include("config/**");

        let session = manager
            .start(StartOptions {
                branch_name: "feat/copy-test",
                dir_name: "feat-copy-test",
                prompt: "test copying files",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_session: Some(&current_session),
                source_branch: Some("main"),
            })
            .unwrap();

        // Verify files were copied
        assert!(session.path.join(".envrc").exists());
        assert!(session.path.join("config/local.json").exists());
        // README.md should not be copied (not in include patterns)
        assert!(!session.path.join("README.md").exists());

        // Verify content
        assert_eq!(
            std::fs::read_to_string(session.path.join(".envrc")).unwrap(),
            "export FOO=bar"
        );
    }

    #[test]
    fn test_session_start_copies_files_with_exclude() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        // Create a "current session" directory with files
        let current_session = dir.path().join("current");
        std::fs::create_dir_all(current_session.join("config")).unwrap();
        std::fs::write(current_session.join("config/settings.json"), "{}").unwrap();
        std::fs::write(current_session.join("config/secrets.json"), "secret!").unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let manager = SessionManager::new(mock);

        let config = WorktreeConfig::new()
            .with_default_target("./worktrees")
            .with_copy_include("config/**")
            .with_copy_exclude("**/secrets.json");

        let session = manager
            .start(StartOptions {
                branch_name: "feat/exclude-test",
                dir_name: "feat-exclude-test",
                prompt: "test exclude patterns",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_session: Some(&current_session),
                source_branch: Some("main"),
            })
            .unwrap();

        // settings.json should be copied
        assert!(session.path.join("config/settings.json").exists());
        // secrets.json should NOT be copied (excluded)
        assert!(!session.path.join("config/secrets.json").exists());
    }
}
