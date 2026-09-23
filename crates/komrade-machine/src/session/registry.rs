use super::Session;
use super::matcher::SessionMatch;
use super::tree::SessionTree;
use crate::prelude::*;
use std::fs;
use std::path::PathBuf;
use thiserror::Error;

pub trait SessionStore {
    fn save(&self, session: &Session) -> Result<(), RegistryError>;
    fn list(&self, opts: ListOpts) -> Result<Vec<Session>, RegistryError>;
    fn get(&self, id: impl AsRef<str>) -> Result<Option<Session>, RegistryError>;

    /// Find sessions matching a query (id, directory name, branch, or prompt word).
    /// Returns all matching sessions. Caller decides how to handle 0, 1, or many results.
    fn find(&self, query: &str) -> Result<Vec<Session>, RegistryError>;

    /// Find exactly one session matching a query.
    /// Returns an error if no session is found or if multiple sessions match.
    fn find_one(&self, query: &str) -> Result<Session, RegistryError>;

    /// Remove a session from the registry
    fn remove(&self, id: impl AsRef<str>) -> Result<(), RegistryError>;

    /// Get all sessions as a tree structure
    /// Sessions are linked based on their `parent` field.
    /// Sessions whose parent is not in the registry become root nodes (orphans).
    /// Includes stale sessions (worktree path doesn't exist).
    fn tree(&self) -> Result<SessionTree, RegistryError> {
        let sessions = self.list(ListOpts::new())?;
        Ok(SessionTree::build(sessions))
    }
}

/// Options for listing sessions
#[derive(Debug, Clone)]
pub struct ListOpts {
    /// Include sessions whose worktree path no longer exists.
    /// Default is true (stale sessions are included).
    pub include_stale: bool,
}

impl Default for ListOpts {
    fn default() -> Self {
        Self {
            include_stale: true,
        }
    }
}

impl ListOpts {
    /// Create new ListOpts with default values
    pub fn new() -> Self {
        Self::default()
    }

    /// Include stale sessions in the results
    pub fn include_stale(mut self, include: bool) -> Self {
        self.include_stale = include;
        self
    }
}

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
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Multiple sessions match '{0}'")]
    Ambiguous(String, Vec<Session>),
}

/// Central registry for session storage at ~/.local/share/komrade/sessions/
#[derive(Clone)]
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
}

impl SessionStore for Registry {
    /// Save a session to the registry
    #[tracing::instrument(skip_all)]
    fn save(&self, session: &Session) -> Result<(), RegistryError> {
        let path = self.session_path(session.id.as_str());
        let content = toml::to_string_pretty(session).map_err(RegistryError::SerializeError)?;
        fs::write(&path, content).map_err(RegistryError::WriteError)?;
        Ok(())
    }

    /// List all sessions in the registry
    #[tracing::instrument(skip_all)]
    fn list(&self, opts: ListOpts) -> Result<Vec<Session>, RegistryError> {
        let mut sessions = Vec::new();

        let entries = fs::read_dir(&self.sessions_dir).map_err(RegistryError::ReadError)?;

        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "toml") {
                match Session::from_file(&path) {
                    Ok(session) => {
                        if opts.include_stale || !session.is_stale() {
                            sessions.push(session);
                        }
                    }
                    Err(e) => {
                        tracing::warn!("Failed to load session from {:?}: {}", path, e);
                    }
                }
            }
        }

        // Sort by creation time, newest first
        sessions.sort_by_key(|s| std::cmp::Reverse(s.created_at));

        Ok(sessions)
    }

    /// Get a session by ID
    #[tracing::instrument(skip_all)]
    fn get(&self, id: impl AsRef<str>) -> Result<Option<Session>, RegistryError> {
        let path = self.session_path(id.as_ref());
        match Session::from_file(&path) {
            Ok(session) => Ok(Some(session)),
            Err(RegistryError::ReadError(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }

    #[tracing::instrument(skip_all, fields(query))]
    fn find(&self, query: &str) -> Result<Vec<Session>, RegistryError> {
        let sessions = self.list(ListOpts::new())?;
        Ok(sessions.find_matches(query).into_iter().cloned().collect())
    }

    #[tracing::instrument(skip_all, fields(query))]
    fn find_one(&self, query: &str) -> Result<Session, RegistryError> {
        let matches = self.find(query)?;
        match &matches[..] {
            [] => bail!(RegistryError::NotFound(query.to_string())),
            [session] => Ok(session.clone()),
            _ => bail!(RegistryError::Ambiguous(query.to_string(), matches)),
        }
    }

    fn remove(&self, id: impl AsRef<str>) -> Result<(), RegistryError> {
        let path = self.session_path(id.as_ref());
        if path.exists() {
            fs::remove_file(&path).map_err(RegistryError::RemoveError)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn registry_is_send_and_sync() {
        assert_send::<Registry>();
        assert_sync::<Registry>();
    }

    #[test]
    fn test_registry_save_and_list() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a session with a path that exists (use the temp dir itself)
        let session = Session::builder()
            .path(dir.path())
            .branch("fix/api-bug")
            .prompt("fix the api bug")
            .build();

        registry.save(&session).unwrap();

        let sessions = registry.list(ListOpts::default()).unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, session.id);
        assert_eq!(sessions[0].branch, "fix/api-bug");
    }

    #[test]
    fn test_registry_get() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        let session = Session::builder()
            .path(dir.path())
            .branch("fix/api-bug")
            .prompt("fix the api bug")
            .build();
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

        let session = Session::builder()
            .path(dir.path())
            .branch("fix/api-bug")
            .prompt("fix the api bug")
            .build();
        let id = session.id.clone();

        registry.save(&session).unwrap();
        registry.remove(&id).unwrap();

        let sessions = registry.list(ListOpts::default()).unwrap();
        assert!(sessions.is_empty());
    }

    #[test]
    fn test_registry_includes_stale_by_default() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        let session = Session::builder()
            .path("/nonexistent/path")
            .branch("fix/api-bug")
            .prompt("fix the api bug")
            .build();

        registry.save(&session).unwrap();

        let sessions = registry.list(ListOpts::default()).unwrap();
        assert_eq!(sessions.len(), 1);
        assert!(sessions[0].is_stale());
    }

    #[test]
    fn test_registry_includes_stale_when_requested() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a session with a non-existent path
        let session = Session::builder()
            .path("/nonexistent/path")
            .branch("fix/api-bug")
            .prompt("fix the api bug")
            .build();
        let id = session.id.clone();

        registry.save(&session).unwrap();

        // List with include_stale should include the stale entry
        let sessions = registry
            .list(ListOpts {
                include_stale: true,
            })
            .unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, id);

        // File should still exist
        assert!(registry.session_path(id.as_str()).exists());
    }
}
