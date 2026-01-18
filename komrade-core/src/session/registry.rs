use super::tree::SessionTree;
use super::Session;
use crate::worktree::OriginError;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum RegistryError {
    #[error("Failed to create registry directory: {0}")]
    CreateDirError(#[source] std::io::Error),
    #[error("Failed to read session file: {0}")]
    ReadError(#[source] std::io::Error),
    #[error("Failed to write session file: {0}")]
    WriteError(#[source] std::io::Error),
    #[error("Failed to parse session file: {0}")]
    ParseError(#[source] toml::de::Error),
    #[error("Failed to serialize session: {0}")]
    SerializeError(#[source] toml::ser::Error),
    #[error("Failed to remove session file: {0}")]
    RemoveError(#[source] std::io::Error),
    #[error("Could not determine data directory")]
    NoDataDir,
    #[error("Failed to read origin file: {0}")]
    OriginError(#[from] OriginError),
}

/// Central registry for session storage at ~/.local/share/komrade/sessions/
pub struct Registry {
    sessions_dir: PathBuf,
}

impl Registry {
    /// Create a registry using the default XDG data directory
    pub fn new() -> Result<Self, RegistryError> {
        let data_dir = dirs::data_dir().ok_or(RegistryError::NoDataDir)?;
        let sessions_dir = data_dir.join("komrade").join("sessions");
        Self::with_path(sessions_dir)
    }

    /// Create a registry with a custom path (for testing)
    pub fn with_path(sessions_dir: PathBuf) -> Result<Self, RegistryError> {
        fs::create_dir_all(&sessions_dir).map_err(RegistryError::CreateDirError)?;
        Ok(Self { sessions_dir })
    }

    /// Get the path to a session file
    fn session_path(&self, id: &str) -> PathBuf {
        self.sessions_dir.join(format!("{}.toml", id))
    }

    /// Save a session to the registry
    pub fn save(&self, session: &Session) -> Result<(), RegistryError> {
        let path = self.session_path(&session.id);
        let content = toml::to_string_pretty(session).map_err(RegistryError::SerializeError)?;
        fs::write(&path, content).map_err(RegistryError::WriteError)?;
        Ok(())
    }

    /// List all sessions in the registry
    pub fn list(&self) -> Result<Vec<Session>, RegistryError> {
        let mut sessions = Vec::new();

        let entries = fs::read_dir(&self.sessions_dir).map_err(RegistryError::ReadError)?;

        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "toml") {
                match self.load_session(&path) {
                    Ok(session) => {
                        // Verify the path still exists, skip stale entries
                        if session.path.exists() {
                            sessions.push(session);
                        } else {
                            // Clean up stale entry
                            let _ = fs::remove_file(&path);
                        }
                    }
                    Err(e) => {
                        tracing::warn!("Failed to load session from {:?}: {}", path, e);
                    }
                }
            }
        }

        // Sort by creation time, newest first
        sessions.sort_by(|a, b| b.created_at.cmp(&a.created_at));

        Ok(sessions)
    }

    /// Get a session by ID
    pub fn get(&self, id: &str) -> Result<Option<Session>, RegistryError> {
        let path = self.session_path(id);
        if !path.exists() {
            return Ok(None);
        }
        self.load_session(&path).map(Some)
    }

    /// Remove a session from the registry
    pub fn remove(&self, id: &str) -> Result<(), RegistryError> {
        let path = self.session_path(id);
        if path.exists() {
            fs::remove_file(&path).map_err(RegistryError::RemoveError)?;
        }
        Ok(())
    }

    /// Get all sessions as a tree structure
    ///
    /// Sessions are linked based on their origin.worktree field.
    /// Sessions whose parent is not in the registry become root nodes (orphans).
    pub fn tree(&self) -> Result<SessionTree, RegistryError> {
        let sessions = self.list()?;
        Ok(SessionTree::build(sessions)?)
    }

    /// Load a session from a file
    fn load_session(&self, path: &Path) -> Result<Session, RegistryError> {
        let content = fs::read_to_string(path).map_err(RegistryError::ReadError)?;
        toml::from_str(&content).map_err(RegistryError::ParseError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_registry_save_and_list() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a session with a path that exists (use the temp dir itself)
        let session = Session::new(
            dir.path().to_path_buf(),
            "fix/api-bug".to_string(),
            "fix the api bug".to_string(),
        );

        registry.save(&session).unwrap();

        let sessions = registry.list().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, session.id);
        assert_eq!(sessions[0].branch, "fix/api-bug");
    }

    #[test]
    fn test_registry_get() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        let session = Session::new(
            dir.path().to_path_buf(),
            "fix/api-bug".to_string(),
            "fix the api bug".to_string(),
        );
        let id = session.id.clone();

        registry.save(&session).unwrap();

        let found = registry.get(&id).unwrap();
        assert!(found.is_some());
        assert_eq!(found.unwrap().branch, "fix/api-bug");

        let not_found = registry.get("nonexistent").unwrap();
        assert!(not_found.is_none());
    }

    #[test]
    fn test_registry_remove() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        let session = Session::new(
            dir.path().to_path_buf(),
            "fix/api-bug".to_string(),
            "fix the api bug".to_string(),
        );
        let id = session.id.clone();

        registry.save(&session).unwrap();
        registry.remove(&id).unwrap();

        let sessions = registry.list().unwrap();
        assert!(sessions.is_empty());
    }

    #[test]
    fn test_registry_cleans_stale_entries() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a session with a non-existent path
        let session = Session::new(
            PathBuf::from("/nonexistent/path"),
            "fix/api-bug".to_string(),
            "fix the api bug".to_string(),
        );

        registry.save(&session).unwrap();

        // List should clean up the stale entry
        let sessions = registry.list().unwrap();
        assert!(sessions.is_empty());

        // File should be removed
        assert!(!registry.session_path(&session.id).exists());
    }
}
