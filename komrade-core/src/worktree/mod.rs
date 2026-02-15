//! Worktree management - git operations for creating and managing worktrees.
#![allow(clippy::collapsible_if)]
#![allow(clippy::module_inception)]

mod copy;
pub mod pattern;
mod worktree;

pub use copy::{CopyError, copy_files};
pub use pattern::{PatternError, PatternSet};
pub use worktree::Worktree;

use crate::config::{BranchConfig, OnConflict, WorktreeConfig};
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
    #[error("Branch already exists: {0}")]
    BranchConflict(String),
}

/// Result of worktree creation.
#[derive(Debug, Clone)]
pub struct WorktreeResult {
    /// Path to the created worktree directory
    pub path: PathBuf,
    /// Branch name checked out in the worktree
    pub branch: String,
    /// Directory name
    pub dir_name: String,
    /// Source branch (if created from another branch)
    pub source_branch: Option<String>,
    /// Whether an existing worktree was reused
    pub reused: bool,
}

/// Optional parameters for worktree creation.
#[derive(Debug, Default)]
pub struct CreateOptions<'a> {
    /// Current worktree path (for sibling placement and file copying)
    pub current_worktree: Option<&'a Path>,
    /// Source branch name (for tracking where the branch was created from)
    pub source_branch: Option<&'a str>,
}

/// Options for worktree creation.
#[derive(Debug, Default)]
pub struct CreateOpts<'a> {
    /// Current worktree path (for sibling placement and file copying)
    pub current_worktree: Option<&'a Path>,
    /// Source branch name (for tracking where the branch was created from)
    pub source_branch: Option<&'a str>,
    /// How to handle branch name conflicts
    pub on_conflict: OnConflict,
}

/// Manages git worktree operations.
///
/// This struct handles:
/// - Creating git worktrees
/// - Branch creation if needed
/// - File copying from source worktree
/// - Branch conflict resolution
pub struct WorktreeManager<'a, G: GitBackend> {
    git: G,
    config: &'a WorktreeConfig,
    branch_config: &'a BranchConfig,
    config_dir: Option<&'a Path>,
}

impl<'a, G: GitBackend> WorktreeManager<'a, G> {
    pub fn new(
        git: G,
        config: &'a WorktreeConfig,
        branch_config: &'a BranchConfig,
        config_dir: Option<&'a Path>,
    ) -> Self {
        Self {
            git,
            config,
            branch_config,
            config_dir,
        }
    }

    /// Create a new git worktree (legacy API, will be removed in a future refactor).
    #[tracing::instrument(skip_all, fields(branch_name, dir_name))]
    pub fn create(
        &self,
        branch_name: &str,
        dir_name: &str,
        opts: CreateOptions,
    ) -> Result<WorktreeResult, WorktreeError> {
        self.create_worktree(
            branch_name,
            dir_name,
            &CreateOpts {
                current_worktree: opts.current_worktree,
                source_branch: opts.source_branch,
                on_conflict: OnConflict::Error,
            },
        )
    }

    /// Create a worktree from an explicit branch name.
    ///
    /// The directory name is derived by replacing `/` with `-` in the branch name.
    /// Branch conflicts are resolved according to `opts.on_conflict`.
    #[tracing::instrument(skip_all, fields(branch))]
    pub fn create_from_branch(
        &self,
        branch: &str,
        opts: CreateOpts,
    ) -> Result<WorktreeResult, WorktreeError> {
        let dir_name = branch.replace('/', "-");
        let (branch_name, dir_name) = self.resolve_conflict(branch, &dir_name, &opts)?;
        self.create_worktree(&branch_name, &dir_name, &opts)
    }

    /// Create a worktree from a natural-language prompt.
    ///
    /// Uses [`BranchNameBuilder`] to derive the branch name and directory name
    /// from the prompt. Branch conflicts are resolved according to `opts.on_conflict`.
    #[tracing::instrument(skip_all, fields(prompt))]
    pub fn create_from_prompt(
        &self,
        prompt: &str,
        opts: CreateOpts,
    ) -> Result<WorktreeResult, WorktreeError> {
        let mut builder = crate::branch::BranchNameBuilder::new(self.branch_config);
        builder.parse_input(prompt);
        let branch = builder.build();
        let dir_name = builder.worktree_dir_name();
        let (branch_name, dir_name) = self.resolve_conflict(&branch, &dir_name, &opts)?;
        self.create_worktree(&branch_name, &dir_name, &opts)
    }

    fn create_worktree(
        &self,
        branch_name: &str,
        dir_name: &str,
        opts: &CreateOpts,
    ) -> Result<WorktreeResult, WorktreeError> {
        let repo_root = self.git.repo_root()?;
        let target_dir = self.resolve_target_dir(branch_name, opts.current_worktree, &repo_root)?;
        let worktree_path = target_dir.join(dir_name);

        if !self.git.branch_exists(branch_name)? {
            self.git.create_branch(branch_name, None)?;
        }

        self.git.add_worktree(&worktree_path, branch_name)?;

        if let Some(current) = opts.current_worktree {
            if !self.config.copy.include.is_empty() {
                copy_files(current, &worktree_path, &self.config.copy)?;
            }
        }

        Ok(WorktreeResult {
            path: worktree_path,
            branch: branch_name.to_string(),
            dir_name: dir_name.to_string(),
            source_branch: opts.source_branch.map(|s| s.to_string()),
            reused: false,
        })
    }

    fn resolve_conflict(
        &self,
        branch: &str,
        dir_name: &str,
        opts: &CreateOpts,
    ) -> Result<(String, String), WorktreeError> {
        if !self.git.branch_exists(branch)? {
            return Ok((branch.to_string(), dir_name.to_string()));
        }

        match opts.on_conflict {
            OnConflict::Error => Err(WorktreeError::BranchConflict(branch.to_string())),
            OnConflict::Suffix => {
                let mut suffix = 2;
                loop {
                    let candidate = format!("{}-{}", branch, suffix);
                    if !self.git.branch_exists(&candidate)? {
                        let candidate_dir = format!("{}-{}", dir_name, suffix);
                        return Ok((candidate, candidate_dir));
                    }
                    suffix += 1;
                    if suffix > 100 {
                        return Err(WorktreeError::BranchConflict(format!(
                            "{} (too many conflicts)",
                            branch
                        )));
                    }
                }
            }
        }
    }

    fn resolve_target_dir(
        &self,
        branch_name: &str,
        current_worktree: Option<&Path>,
        repo_root: &Path,
    ) -> Result<PathBuf, WorktreeError> {
        // If we have a current worktree, create as sibling
        if let Some(current) = current_worktree {
            if let Some(parent) = current.parent() {
                return Ok(parent.to_path_buf());
            }
        }

        // Use config rules if available
        if let Some(config_dir) = self.config_dir {
            return Ok(resolve_target_dir(self.config, branch_name, config_dir));
        }

        // Fallback: parent of repo root
        repo_root
            .parent()
            .map(|p| p.to_path_buf())
            .ok_or_else(|| WorktreeError::ParentNotFound(repo_root.display().to_string()))
    }

    /// Resolve target directory based on branch name pattern matching.
    pub fn resolve_target_for_branch(&self, branch_name: &str) -> Option<PathBuf> {
        let config_dir = self.config_dir?;
        Some(resolve_target_dir(self.config, branch_name, config_dir))
    }
}

/// Resolve the target directory based on worktree config and current branch.
/// Returns the directory where the worktree should be created.
fn resolve_target_dir(config: &WorktreeConfig, current_branch: &str, config_dir: &Path) -> PathBuf {
    let target = config
        .rules
        .iter()
        .find(|r| pattern::matches(current_branch, &r.pattern))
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
    use crate::config::{BranchConfig, OnConflict};
    use crate::git::MockGitBackend;
    use tempfile::tempdir;

    #[test]
    fn test_worktree_create_with_config() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let config = WorktreeConfig::new()
            .with_default_target("./worktrees")
            .with_rule("feat/*", "./worktrees");
        let branch_config = BranchConfig::default();

        let manager = WorktreeManager::new(mock, &config, &branch_config, Some(dir.path()));

        let result = manager
            .create_worktree("feat/login", "feat-login", &CreateOpts::default())
            .unwrap();

        assert_eq!(result.path, worktrees_dir.join("feat-login"));
        assert_eq!(result.branch, "feat/login");
    }

    #[test]
    fn test_worktree_create_without_config_dir() {
        let dir = tempdir().unwrap();
        let repo_dir = dir.path().join("repo");
        std::fs::create_dir_all(&repo_dir).unwrap();

        let mock = MockGitBackend::new(repo_dir);
        let config = WorktreeConfig::default();
        let branch_config = BranchConfig::default();

        let manager = WorktreeManager::new(mock, &config, &branch_config, None);

        let result = manager
            .create_worktree("feat/login", "feat-login", &CreateOpts::default())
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
        let config = WorktreeConfig::new().with_default_target("./worktrees");
        let branch_config = BranchConfig::default();

        let manager = WorktreeManager::new(mock, &config, &branch_config, Some(dir.path()));

        let result = manager
            .create_worktree("fix/bug", "fix-bug", &CreateOpts::default())
            .unwrap();

        assert_eq!(result.path, worktrees_dir.join("fix-bug"));
    }

    #[test]
    fn test_worktree_create_with_source_branch() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let config = WorktreeConfig::new().with_default_target("./worktrees");
        let branch_config = BranchConfig::default();

        let manager = WorktreeManager::new(mock, &config, &branch_config, Some(dir.path()));

        let result = manager
            .create_worktree(
                "feat/test",
                "feat-test",
                &CreateOpts {
                    source_branch: Some("main"),
                    ..Default::default()
                },
            )
            .unwrap();

        assert_eq!(result.source_branch, Some("main".to_string()));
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
        let config = WorktreeConfig::new()
            .with_default_target("./worktrees")
            .with_copy_include(".envrc")
            .with_copy_include("config/**");
        let branch_config = BranchConfig::default();

        let manager = WorktreeManager::new(mock, &config, &branch_config, Some(dir.path()));

        let result = manager
            .create_worktree(
                "feat/copy-test",
                "feat-copy-test",
                &CreateOpts {
                    current_worktree: Some(&current_worktree),
                    source_branch: Some("main"),
                    ..Default::default()
                },
            )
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
        let config = WorktreeConfig::new()
            .with_default_target("./worktrees")
            .with_copy_include("config/**")
            .with_copy_exclude("**/secrets.json");
        let branch_config = BranchConfig::default();

        let manager = WorktreeManager::new(mock, &config, &branch_config, Some(dir.path()));

        let result = manager
            .create_worktree(
                "feat/exclude-test",
                "feat-exclude-test",
                &CreateOpts {
                    current_worktree: Some(&current_worktree),
                    source_branch: Some("main"),
                    ..Default::default()
                },
            )
            .unwrap();

        // settings.json should be copied
        assert!(result.path.join("config/settings.json").exists());
        // secrets.json should NOT be copied (excluded)
        assert!(!result.path.join("config/secrets.json").exists());
    }

    #[test]
    fn test_create_from_branch() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let config = WorktreeConfig::new().with_default_target("./worktrees");
        let branch_config = BranchConfig::default();

        let manager = WorktreeManager::new(mock, &config, &branch_config, Some(dir.path()));

        let result = manager
            .create_from_branch("feat/my-feature", CreateOpts::default())
            .unwrap();

        assert_eq!(result.branch, "feat/my-feature");
        assert_eq!(result.dir_name, "feat-my-feature");
        assert_eq!(result.path, worktrees_dir.join("feat-my-feature"));
    }

    #[test]
    fn test_create_from_branch_suffix_conflict() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        mock.create_branch("my-branch", None).unwrap();

        let config = WorktreeConfig::new().with_default_target("./worktrees");
        let branch_config = BranchConfig::default();

        let manager = WorktreeManager::new(mock, &config, &branch_config, Some(dir.path()));

        let result = manager
            .create_from_branch(
                "my-branch",
                CreateOpts {
                    on_conflict: OnConflict::Suffix,
                    ..Default::default()
                },
            )
            .unwrap();

        assert_eq!(result.branch, "my-branch-2");
        assert_eq!(result.dir_name, "my-branch-2");
    }

    #[test]
    fn test_create_from_branch_error_conflict() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        mock.create_branch("my-branch", None).unwrap();

        let config = WorktreeConfig::new().with_default_target("./worktrees");
        let branch_config = BranchConfig::default();

        let manager = WorktreeManager::new(mock, &config, &branch_config, Some(dir.path()));

        let result = manager.create_from_branch(
            "my-branch",
            CreateOpts {
                on_conflict: OnConflict::Error,
                ..Default::default()
            },
        );

        assert!(result.is_err());
    }

    #[test]
    fn test_create_from_prompt() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        let config = WorktreeConfig::new().with_default_target("./worktrees");
        let branch_config = BranchConfig {
            components: vec!["api".to_string()],
            ..BranchConfig::default()
        };

        let manager = WorktreeManager::new(mock, &config, &branch_config, Some(dir.path()));

        let result = manager
            .create_from_prompt("fix api login bug", CreateOpts::default())
            .unwrap();

        assert_eq!(result.branch, "fix/api/login-bug");
        assert_eq!(result.dir_name, "fix-api-login-bug");
        assert_eq!(result.path, worktrees_dir.join("fix-api-login-bug"));
    }

    #[test]
    fn test_create_from_prompt_suffix_conflict() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let mock = MockGitBackend::new(dir.path().join("repo"));
        mock.create_branch("feat/something", None).unwrap();

        let config = WorktreeConfig::new().with_default_target("./worktrees");
        let branch_config = BranchConfig::default();

        let manager = WorktreeManager::new(mock, &config, &branch_config, Some(dir.path()));

        let result = manager
            .create_from_prompt(
                "something",
                CreateOpts {
                    on_conflict: OnConflict::Suffix,
                    ..Default::default()
                },
            )
            .unwrap();

        assert_eq!(result.branch, "feat/something-2");
        assert_eq!(result.dir_name, "feat-something-2");
    }
}
