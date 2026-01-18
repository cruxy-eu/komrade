//! Application service for starting a new session.

use crate::config::WorktreeConfig;
use crate::git::GitBackend;
use crate::session::{Session, SessionService, SessionServiceError};
use crate::worktree::{WorktreeError, WorktreeManager, WorktreeOptions, WorktreeOrigin};
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum StartSessionError {
    #[error(transparent)]
    Worktree(#[from] WorktreeError),
    #[error(transparent)]
    Session(#[from] SessionServiceError),
    #[error("Failed to write origin file: {0}")]
    Origin(#[from] crate::worktree::OriginError),
}

/// Input for starting a new session.
pub struct StartSessionInput<'a> {
    /// The branch name for the new session
    pub branch_name: &'a str,
    /// The directory name for the worktree
    pub dir_name: &'a str,
    /// The original prompt/description for this session
    pub prompt: &'a str,
    /// Worktree configuration
    pub config: Option<&'a WorktreeConfig>,
    /// Directory where the config file is located
    pub config_dir: Option<&'a Path>,
    /// Current worktree path (for sibling placement and file copying)
    pub current_worktree: Option<&'a Path>,
    /// Source branch (for origin tracking)
    pub source_branch: Option<&'a str>,
}

/// Application service that orchestrates the "start session" use case.
///
/// This service coordinates between:
/// - `WorktreeManager` (worktree domain) - creates git worktrees
/// - `SessionService` (session domain) - creates and registers sessions
///
/// It also handles writing the origin file which needs both the worktree path
/// and the session ID.
pub struct StartSession<'a, G: GitBackend> {
    worktree_manager: &'a WorktreeManager<G>,
    session_service: &'a SessionService,
}

impl<'a, G: GitBackend> StartSession<'a, G> {
    pub fn new(worktree_manager: &'a WorktreeManager<G>, session_service: &'a SessionService) -> Self {
        Self {
            worktree_manager,
            session_service,
        }
    }

    /// Execute the full "start session" workflow.
    ///
    /// This method:
    /// 1. Creates a git worktree via `WorktreeManager`
    /// 2. Creates and registers a session via `SessionService`
    /// 3. Writes the origin file (`.komrade.local.toml`) with session ID and origin info
    ///
    /// Returns the created `Session`.
    pub fn execute(&self, input: StartSessionInput) -> Result<Session, StartSessionError> {
        // 1. Create the worktree
        let worktree_result = self.worktree_manager.create(WorktreeOptions {
            branch_name: input.branch_name,
            dir_name: input.dir_name,
            config: input.config,
            config_dir: input.config_dir,
            current_worktree: input.current_worktree,
            source_branch: input.source_branch,
        })?;

        // 2. Create and register the session
        let session = self.session_service.create(
            worktree_result.path.clone(),
            worktree_result.branch.clone(),
            input.prompt.to_string(),
        )?;

        // 3. Write the origin file with session ID
        let origin_branch = worktree_result
            .source_branch
            .as_deref()
            .unwrap_or(&worktree_result.branch);

        let origin = WorktreeOrigin::new(
            &session.id,
            origin_branch,
            worktree_result.source_worktree_relative,
        );
        origin.write(&worktree_result.path)?;

        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::MockGitBackend;
    use crate::session::Registry;
    use tempfile::tempdir;

    #[test]
    fn test_start_session_creates_worktree_and_session() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        // Set up dependencies
        let git = MockGitBackend::new(dir.path().join("repo"));
        let worktree_manager = WorktreeManager::new(git);

        let registry = Registry::with_path(dir.path().join("sessions")).unwrap();
        let session_service = SessionService::new(registry);

        let config = WorktreeConfig::new().with_default_target("./worktrees");

        // Execute
        let start = StartSession::new(&worktree_manager, &session_service);
        let session = start
            .execute(StartSessionInput {
                branch_name: "feat/test",
                dir_name: "feat-test",
                prompt: "test feature",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_worktree: None,
                source_branch: None,
            })
            .unwrap();

        // Verify session
        assert_eq!(session.branch, "feat/test");
        assert_eq!(session.prompt, "test feature");
        assert_eq!(session.path, worktrees_dir.join("feat-test"));

        // Verify origin file was written
        let origin_file = session.path.join(".komrade.local.toml");
        assert!(origin_file.exists());

        // Verify origin contents
        let origin = WorktreeOrigin::read(&session.path).unwrap().unwrap();
        assert_eq!(origin.id, session.id);
        assert_eq!(origin.origin.branch, "feat/test");
    }

    #[test]
    fn test_start_session_with_source_branch() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let git = MockGitBackend::new(dir.path().join("repo"));
        let worktree_manager = WorktreeManager::new(git);

        let registry = Registry::with_path(dir.path().join("sessions")).unwrap();
        let session_service = SessionService::new(registry);

        let config = WorktreeConfig::new().with_default_target("./worktrees");

        let start = StartSession::new(&worktree_manager, &session_service);
        let session = start
            .execute(StartSessionInput {
                branch_name: "feat/child",
                dir_name: "feat-child",
                prompt: "child feature",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_worktree: None,
                source_branch: Some("main"),
            })
            .unwrap();

        // Verify origin has the source branch
        let origin = WorktreeOrigin::read(&session.path).unwrap().unwrap();
        assert_eq!(origin.origin.branch, "main");
    }

    #[test]
    fn test_start_session_registers_in_registry() {
        let dir = tempdir().unwrap();
        let worktrees_dir = dir.path().join("worktrees");
        std::fs::create_dir_all(&worktrees_dir).unwrap();

        let git = MockGitBackend::new(dir.path().join("repo"));
        let worktree_manager = WorktreeManager::new(git);

        let registry = Registry::with_path(dir.path().join("sessions")).unwrap();
        let session_service = SessionService::new(registry);

        let config = WorktreeConfig::new().with_default_target("./worktrees");

        let start = StartSession::new(&worktree_manager, &session_service);
        let session = start
            .execute(StartSessionInput {
                branch_name: "feat/registered",
                dir_name: "feat-registered",
                prompt: "registered feature",
                config: Some(&config),
                config_dir: Some(dir.path()),
                current_worktree: None,
                source_branch: None,
            })
            .unwrap();

        // Verify session is in registry
        let found = session_service.get(&session.id).unwrap();
        assert!(found.is_some());
        assert_eq!(found.unwrap().id, session.id);
    }
}
