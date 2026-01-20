//! Use case for starting a new session.

use crate::branch::BranchNameBuilder;
use crate::config::Config;
use crate::git::{GitBackend, GitError, GitoxideBackend};
use crate::session::{Registry, RegistryError, Session};
use crate::worktree::{expand_path, WorktreeError, WorktreeManager, WorktreeOptions};
use crate::ConfigResolver;
use std::path::PathBuf;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum StartSessionError {
    #[error(transparent)]
    Config(#[from] crate::config::ConfigError),
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Worktree(#[from] WorktreeError),
    #[error(transparent)]
    Registry(#[from] RegistryError),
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
/// 4. Creates the worktree
/// 5. Saves the session to the registry
pub fn start_session(input: StartSessionInput) -> Result<StartSessionResult, StartSessionError> {
    let config = ConfigResolver::load(input.config_path)?;

    // Build branch name
    let (branch_name, dir_name) = if let Some(branch) = input.branch_override {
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

    // Create worktree
    let worktree_manager = WorktreeManager::new(git);
    let worktree_result = worktree_manager.create(WorktreeOptions {
        branch_name: &branch_name,
        dir_name: &dir_name,
        config: Some(&config.worktree),
        config_dir: config.config_dir.as_deref(),
        current_worktree: input.cwd.as_deref(),
        source_branch: current_branch.as_deref(),
    })?;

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
}
