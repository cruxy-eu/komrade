//! Use case for starting a new session.

use crate::branch::BranchNameBuilder;
use crate::config::{Config, OnConflict};
use crate::git::{GitBackend, GitError, GitoxideBackend};
use crate::session::{ListOpts, Registry, RegistryError, Session};
use crate::worktree::{expand_path, CreateOptions, WorktreeError, WorktreeManager};
use crate::ConfigResolver;
use std::path::PathBuf;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum StartSessionError {
    #[error("Failed to load config: {0}")]
    Config(#[from] crate::config::ConfigError),
    #[error("{0}")]
    Git(String),
    #[error("{0}")]
    Worktree(String),
    #[error(transparent)]
    Registry(#[from] RegistryError),
    #[error("Branch '{0}' already exists")]
    BranchConflict(String),
}

impl From<GitError> for StartSessionError {
    fn from(e: GitError) -> Self {
        match e {
            GitError::BranchExists(name) => StartSessionError::BranchConflict(name),
            other => StartSessionError::Git(other.to_string()),
        }
    }
}

impl From<WorktreeError> for StartSessionError {
    fn from(e: WorktreeError) -> Self {
        match e {
            WorktreeError::GitError(GitError::BranchExists(name)) => {
                StartSessionError::BranchConflict(name)
            }
            other => StartSessionError::Worktree(other.to_string()),
        }
    }
}

/// Input for starting a new session.
pub struct StartSessionInput {
    /// The description/prompt for the session (e.g., "fix api login bug")
    pub description: String,
    /// Optional branch name override (skips branch name generation)
    pub branch_override: Option<String>,
    /// Optional path to config file
    pub config_path: Option<PathBuf>,
    /// Current working directory (for sibling worktree placement and file copying)
    pub cwd: Option<PathBuf>,
}

/// Result of starting a new session.
pub struct StartSessionResult {
    pub session: Session,
    pub config: Config,
}

/// Execute the "start session" use case.
///
/// This function:
/// 1. Loads configuration
/// 2. Builds the branch name from description (or uses override)
/// 3. Opens the git repository
/// 4. Handles branch conflicts based on on_conflict config
/// 5. Creates the worktree
/// 6. Saves the session to the registry
pub fn start_session(input: StartSessionInput) -> Result<StartSessionResult, StartSessionError> {
    let config = ConfigResolver::load(input.config_path)?;

    // Build branch name
    let (mut branch_name, mut dir_name) = if let Some(branch) = input.branch_override.clone() {
        let dir = branch.replace('/', "-");
        (branch, dir)
    } else {
        let mut builder = BranchNameBuilder::new(&config.branch);
        builder.parse_input(&input.description);
        (builder.build(), builder.worktree_dir_name())
    };

    // Open git repo
    let git = open_git_repo(&config)?;
    let current_branch = git.current_branch().ok();

    // Handle branch conflicts
    if git.branch_exists(&branch_name)? {
        match config.branch.on_conflict {
            OnConflict::Error => {
                return Err(StartSessionError::BranchConflict(branch_name));
            }
            OnConflict::Reuse => {
                // Try to find existing session with this branch
                let registry = Registry::new()?;
                let sessions = registry.list(ListOpts::new())?;
                if let Some(existing) = sessions.iter().find(|s| s.branch == branch_name) {
                    return Ok(StartSessionResult {
                        session: existing.clone(),
                        config,
                    });
                }
                // Branch exists but no session - continue to create worktree with existing branch
            }
            OnConflict::Suffix => {
                // Find a unique branch name with suffix
                let base_branch = branch_name.clone();
                let base_dir = dir_name.clone();
                let mut suffix = 2;
                while git.branch_exists(&branch_name)? {
                    branch_name = format!("{}-{}", base_branch, suffix);
                    dir_name = format!("{}-{}", base_dir, suffix);
                    suffix += 1;
                    if suffix > 100 {
                        return Err(StartSessionError::BranchConflict(format!(
                            "{} (too many conflicts)",
                            base_branch
                        )));
                    }
                }
            }
        }
    }

    // Create worktree
    let worktree_manager = WorktreeManager::new(git, &config.worktree, config.config_dir.as_deref());
    let worktree_result = worktree_manager.create(
        &branch_name,
        &dir_name,
        CreateOptions {
            current_worktree: input.cwd.as_deref(),
            source_branch: current_branch.as_deref(),
        },
    )?;

    // Save session
    let session = Session::builder()
        .path(worktree_result.path.clone())
        .branch(worktree_result.branch.clone())
        .prompt(input.description)
        .build();
    let registry = Registry::new()?;
    registry.save(&session)?;

    Ok(StartSessionResult { session, config })
}

fn open_git_repo(config: &Config) -> Result<GitoxideBackend, GitError> {
    match (&config.worktree.repo, &config.config_dir) {
        (Some(repo_path), Some(config_dir)) => {
            let resolved = expand_path(repo_path, config_dir);
            GitoxideBackend::open(&resolved)
        }
        _ => GitoxideBackend::open_current_dir(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worktree::WorktreeError;

    #[test]
    fn test_start_session_input() {
        let input = StartSessionInput {
            description: "fix the bug".to_string(),
            branch_override: None,
            config_path: None,
            cwd: None,
        };
        assert_eq!(input.description, "fix the bug");
    }

    #[test]
    fn test_git_error_branch_exists_converts_to_branch_conflict() {
        let git_error = GitError::BranchExists("feat/login".to_string());
        let start_error: StartSessionError = git_error.into();
        assert!(matches!(start_error, StartSessionError::BranchConflict(name) if name == "feat/login"));
    }

    #[test]
    fn test_worktree_error_branch_exists_converts_to_branch_conflict() {
        let worktree_error = WorktreeError::GitError(GitError::BranchExists("fix/bug".to_string()));
        let start_error: StartSessionError = worktree_error.into();
        assert!(matches!(start_error, StartSessionError::BranchConflict(name) if name == "fix/bug"));
    }

    #[test]
    fn test_other_worktree_errors_convert_to_worktree() {
        let worktree_error = WorktreeError::ParentNotFound("/some/path".to_string());
        let start_error: StartSessionError = worktree_error.into();
        assert!(matches!(start_error, StartSessionError::Worktree(_)));
    }
}
