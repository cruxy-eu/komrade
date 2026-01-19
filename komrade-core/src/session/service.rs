//! Session domain service for managing session lifecycle.

use super::{ListOpts, Registry, RegistryError, Session};
use std::path::PathBuf;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum SessionServiceError {
    #[error(transparent)]
    Registry(#[from] RegistryError),
}

/// Service for session lifecycle management.
///
/// This service handles:
/// - Creating sessions (generating ULID, storing in registry)
/// - Deleting sessions (removing from registry)
/// - Listing sessions
///
/// Note: This service does NOT handle git/worktree operations.
/// Use `WorktreeManager` for that, then pass the result here.
pub struct SessionService {
    registry: Registry,
}

impl SessionService {
    /// Create a new session service.
    pub fn new(registry: Registry) -> Self {
        Self { registry }
    }

    /// Create and register a new session.
    ///
    /// This method:
    /// 1. Creates a Session with a new ULID
    /// 2. Saves it to the registry
    ///
    /// The `path` should be an existing worktree directory (created by `WorktreeManager`).
    pub fn create(
        &self,
        path: PathBuf,
        branch: String,
        prompt: String,
    ) -> Result<Session, SessionServiceError> {
        let session = Session::new(path, branch, prompt);
        self.registry.save(&session)?;
        Ok(session)
    }

    /// Delete a session by ID.
    ///
    /// Note: This does NOT remove the git worktree. Use `WorktreeManager` for that.
    pub fn delete(&self, session_id: &str) -> Result<(), SessionServiceError> {
        self.registry.remove(session_id)?;
        Ok(())
    }

    /// List all sessions.
    pub fn list(&self, opts: ListOpts) -> Result<Vec<Session>, SessionServiceError> {
        Ok(self.registry.list(opts)?)
    }

    /// Get a session by ID.
    pub fn get(&self, session_id: &str) -> Result<Option<Session>, SessionServiceError> {
        Ok(self.registry.get(session_id)?)
    }

    /// Get direct access to the registry (for tree building, etc.).
    pub fn registry(&self) -> &Registry {
        &self.registry
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn create_test_service() -> (SessionService, tempfile::TempDir) {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();
        (SessionService::new(registry), dir)
    }

    #[test]
    fn test_create_session() {
        let (service, dir) = create_test_service();

        // Create a fake worktree path
        let worktree_path = dir.path().join("my-worktree");
        std::fs::create_dir_all(&worktree_path).unwrap();

        let session = service
            .create(
                worktree_path.clone(),
                "feat/test".to_string(),
                "test feature".to_string(),
            )
            .unwrap();

        assert_eq!(session.path, worktree_path);
        assert_eq!(session.branch, "feat/test");
        assert_eq!(session.prompt, "test feature");
        assert_eq!(session.id.len(), 21); // nanoid length
    }

    #[test]
    fn test_list_sessions() {
        let (service, dir) = create_test_service();

        // Create worktree directories
        let path1 = dir.path().join("worktree1");
        let path2 = dir.path().join("worktree2");
        std::fs::create_dir_all(&path1).unwrap();
        std::fs::create_dir_all(&path2).unwrap();

        service
            .create(path1, "feat/one".to_string(), "first".to_string())
            .unwrap();
        service
            .create(path2, "feat/two".to_string(), "second".to_string())
            .unwrap();

        let sessions = service.list(ListOpts::default()).unwrap();
        assert_eq!(sessions.len(), 2);
    }

    #[test]
    fn test_delete_session() {
        let (service, dir) = create_test_service();

        let path = dir.path().join("worktree");
        std::fs::create_dir_all(&path).unwrap();

        let session = service
            .create(path, "feat/test".to_string(), "test".to_string())
            .unwrap();

        let session_id = session.id.clone();
        service.delete(&session_id).unwrap();

        let result = service.get(&session_id).unwrap();
        assert!(result.is_none());
    }
}
