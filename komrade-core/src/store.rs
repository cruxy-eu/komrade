use std::future::Future;
use std::path::PathBuf;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum StoreError {
    #[error("Failed to save session: {0}")]
    SaveError(String),
    #[error("Failed to list sessions: {0}")]
    ListError(String),
    #[error("Failed to remove session: {0}")]
    RemoveError(String),
    #[error("Session not found: {0}")]
    NotFound(String),
}

/// A komrade session representing a worktree with its associated context
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// Unique identifier for this session (e.g., tmux window ID)
    pub id: String,
    /// Path to the main git repository
    pub repo_path: PathBuf,
    /// Path to the worktree directory
    pub worktree_path: PathBuf,
    /// Branch name checked out in this worktree
    pub branch: String,
}

impl Session {
    pub fn new(id: String, repo_path: PathBuf, worktree_path: PathBuf, branch: String) -> Self {
        Self {
            id,
            repo_path,
            worktree_path,
            branch,
        }
    }
}

/// Backend for storing session metadata
///
/// Different implementations can store metadata in different ways:
/// - `TmuxStore`: Uses tmux window options (@komrade_* variables)
/// - `InMemoryStore`: For testing
/// - `DaemonStore`: Future implementation for real-time events
pub trait Store: Send + Sync {
    /// Save session metadata
    fn save(&self, session: &Session) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// List all tracked sessions
    fn list(&self) -> impl Future<Output = Result<Vec<Session>, StoreError>> + Send;

    /// Remove a session from the store by its ID
    fn remove(&self, id: &str) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Get a specific session by ID
    fn get(&self, id: &str) -> impl Future<Output = Result<Option<Session>, StoreError>> + Send {
        async move {
            let sessions = self.list().await?;
            Ok(sessions.into_iter().find(|s| s.id == id))
        }
    }
}

/// In-memory store for testing
#[derive(Debug, Default)]
pub struct InMemoryStore {
    entries: std::sync::RwLock<Vec<Session>>,
}

impl InMemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Store for InMemoryStore {
    async fn save(&self, session: &Session) -> Result<(), StoreError> {
        let mut entries = self
            .entries
            .write()
            .map_err(|e| StoreError::SaveError(e.to_string()))?;

        // Update existing or insert new
        if let Some(existing) = entries.iter_mut().find(|e| e.id == session.id) {
            *existing = session.clone();
        } else {
            entries.push(session.clone());
        }
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Session>, StoreError> {
        let entries = self
            .entries
            .read()
            .map_err(|e| StoreError::ListError(e.to_string()))?;
        Ok(entries.clone())
    }

    async fn remove(&self, id: &str) -> Result<(), StoreError> {
        let mut entries = self
            .entries
            .write()
            .map_err(|e| StoreError::RemoveError(e.to_string()))?;
        entries.retain(|e| e.id != id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_in_memory_store_save_and_list() {
        let store = InMemoryStore::new();

        let session = Session::new(
            "window-1".to_string(),
            PathBuf::from("/repo"),
            PathBuf::from("/repo-fix-bug"),
            "fix/api/bug".to_string(),
        );

        store.save(&session).await.unwrap();

        let sessions = store.list().await.unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0], session);
    }

    #[tokio::test]
    async fn test_in_memory_store_update() {
        let store = InMemoryStore::new();

        let session1 = Session::new(
            "window-1".to_string(),
            PathBuf::from("/repo"),
            PathBuf::from("/repo-fix-bug"),
            "fix/api/bug".to_string(),
        );

        let session2 = Session::new(
            "window-1".to_string(),
            PathBuf::from("/repo"),
            PathBuf::from("/repo-fix-bug"),
            "fix/api/updated".to_string(),
        );

        store.save(&session1).await.unwrap();
        store.save(&session2).await.unwrap();

        let sessions = store.list().await.unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].branch, "fix/api/updated");
    }

    #[tokio::test]
    async fn test_in_memory_store_remove() {
        let store = InMemoryStore::new();

        let session = Session::new(
            "window-1".to_string(),
            PathBuf::from("/repo"),
            PathBuf::from("/repo-fix-bug"),
            "fix/api/bug".to_string(),
        );

        store.save(&session).await.unwrap();
        store.remove("window-1").await.unwrap();

        let sessions = store.list().await.unwrap();
        assert!(sessions.is_empty());
    }

    #[tokio::test]
    async fn test_get_session() {
        let store = InMemoryStore::new();

        let session = Session::new(
            "window-1".to_string(),
            PathBuf::from("/repo"),
            PathBuf::from("/repo-fix-bug"),
            "fix/api/bug".to_string(),
        );

        store.save(&session).await.unwrap();

        let found = store.get("window-1").await.unwrap();
        assert_eq!(found, Some(session));

        let not_found = store.get("window-99").await.unwrap();
        assert_eq!(not_found, None);
    }
}
