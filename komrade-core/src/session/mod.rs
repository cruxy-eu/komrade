mod id;
mod matcher;
mod registry;
mod tree;

pub use id::Id;
pub use komrade_kernel::SessionId;
pub use matcher::SessionMatch;
pub use registry::{ListOpts, Registry, RegistryError, SessionStore};
pub use tree::{SessionNode, SessionTree};

use chrono::{DateTime, Utc};
use komrade_pty::Socket;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// A komrade session representing a worktree with its associated context
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Session {
    /// Unique identifier
    pub id: SessionId,
    /// Path to the worktree directory
    pub path: PathBuf,
    /// Branch name checked out in this worktree
    pub branch: String,
    /// Original prompt/description used to create the session
    pub prompt: String,
    /// When the session was created
    pub created_at: DateTime<Utc>,
    /// The worktree path from which this session was created
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<PathBuf>,
    /// Parent session ID (if spawned from another session)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<SessionId>,
    /// Branch from which this session's worktree was created
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_branch: Option<String>,
    /// Socket path for the PTY session.
    /// `None` for sessions created before this field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pty_socket: Option<Socket>,
}

impl Session {
    /// Create a new session builder
    pub fn builder() -> SessionBuilder {
        SessionBuilder::new()
    }

    /// Get the directory name (last component of path)
    pub fn dir_name(&self) -> Option<&str> {
        self.path.file_name().and_then(|n| n.to_str())
    }

    /// Get a short ID (first 8 characters)
    pub fn short_id(&self) -> &str {
        let id = self.id.as_str();
        &id[..8.min(id.len())]
    }

    pub fn branch(&self) -> &str {
        self.branch.as_str()
    }

    /// Check if the session is stale (worktree no longer exists)
    pub fn is_stale(&self) -> bool {
        !self.path.exists()
    }

    /// Resolve the PTY socket: persisted value or derived fallback.
    pub fn resolve_pty_socket(&self) -> Socket {
        self.pty_socket
            .clone()
            .unwrap_or_else(|| self.derive_pty_socket())
    }

    /// Derive the PTY socket for this session.
    ///
    /// Uses `$XDG_RUNTIME_DIR/komrade/` if set, otherwise `/tmp/komrade-<user>/`.
    fn derive_pty_socket(&self) -> Socket {
        let base = if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
            PathBuf::from(runtime_dir).join("komrade")
        } else {
            std::env::temp_dir().join("komrade")
        };
        Socket::new(base.join(format!("{}.sock", self.id)))
    }

    /// Get a shortened path for display: ~/g/t/k/main instead of /Users/tom/git/tomverelst/komrade/main
    pub fn short_path(&self) -> String {
        let path_str = self.path.display().to_string();

        // Replace home directory with ~
        let shortened = if let Some(home) = dirs::home_dir() {
            let home_str = home.display().to_string();
            if path_str.starts_with(&home_str) {
                path_str.replacen(&home_str, "~", 1)
            } else {
                path_str
            }
        } else {
            path_str
        };

        // Split into components, filter out empty
        let parts: Vec<&str> = shortened.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() <= 2 {
            return shortened;
        }

        // Keep first and last, shorten middle
        let mut result = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            if i == 0 || i == parts.len() - 1 {
                result.push(part.to_string());
            } else {
                // Take first char of middle directories
                result.push(part.chars().next().unwrap_or('.').to_string());
            }
        }

        if shortened.starts_with('/') {
            format!("/{}", result.join("/"))
        } else {
            result.join("/")
        }
    }

    /// Load a session from a file
    fn from_file<P: AsRef<Path>>(path: P) -> Result<Session, RegistryError> {
        let content = fs::read_to_string(path).map_err(RegistryError::ReadError)?;
        toml::from_str(&content).map_err(RegistryError::ParseError)
    }
}

pub struct SessionBuilder {
    id: Option<SessionId>,
    path: Option<PathBuf>,
    branch: Option<String>,
    prompt: Option<String>,
    created_at: Option<DateTime<Utc>>,
    source_path: Option<PathBuf>,
    parent: Option<SessionId>,
    source_branch: Option<String>,
    pty_socket: Option<Socket>,
}

impl SessionBuilder {
    pub fn new() -> Self {
        Self {
            id: None,
            path: None,
            branch: None,
            prompt: None,
            created_at: None,
            source_path: None,
            parent: None,
            source_branch: None,
            pty_socket: None,
        }
    }

    pub fn id(mut self, id: impl Into<SessionId>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    pub fn branch(mut self, branch: impl Into<String>) -> Self {
        self.branch = Some(branch.into());
        self
    }

    pub fn prompt(mut self, prompt: impl Into<String>) -> Self {
        self.prompt = Some(prompt.into());
        self
    }

    pub fn created_at(mut self, created_at: DateTime<Utc>) -> Self {
        self.created_at = Some(created_at);
        self
    }

    pub fn source_path(mut self, source_path: impl Into<PathBuf>) -> Self {
        self.source_path = Some(source_path.into());
        self
    }

    pub fn parent(mut self, parent: impl Into<SessionId>) -> Self {
        self.parent = Some(parent.into());
        self
    }

    pub fn source_branch(mut self, source_branch: impl Into<String>) -> Self {
        self.source_branch = Some(source_branch.into());
        self
    }

    pub fn pty_socket(mut self, socket: impl Into<Socket>) -> Self {
        self.pty_socket = Some(socket.into());
        self
    }

    pub fn build(self) -> Session {
        Session {
            id: self.id.unwrap_or_else(SessionId::generate),
            path: self.path.expect("path is required"),
            branch: self.branch.expect("branch is required"),
            prompt: self.prompt.unwrap_or_default(),
            created_at: self.created_at.unwrap_or_else(Utc::now),
            source_path: self.source_path,
            parent: self.parent,
            source_branch: self.source_branch,
            pty_socket: self.pty_socket,
        }
    }
}

impl Default for SessionBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_generates_id() {
        let session = Session::builder()
            .path("/project/fix-bug")
            .branch("fix/api-bug")
            .prompt("fix the api bug")
            .build();

        // ID is 21 characters
        assert_eq!(session.id.as_str().len(), 21);
        // Should be lowercase alphanumeric only
        assert!(
            session
                .id
                .as_str()
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        );
        // No parent by default
        assert!(session.parent.is_none());
    }

    #[test]
    fn test_session_with_parent() {
        let session = Session::builder()
            .path("/project/fix-bug")
            .branch("fix/api-bug")
            .parent("parent123")
            .build();

        assert_eq!(session.parent, Some("parent123".into()));
    }

    #[test]
    fn test_session_short_id() {
        let session = Session::builder()
            .path("/project/fix-bug")
            .branch("fix/api-bug")
            .build();

        assert_eq!(session.short_id().len(), 8);
    }

    #[test]
    fn test_session_dir_name() {
        let session = Session::builder()
            .path("/project/0.13/fix-bug")
            .branch("fix/api-bug")
            .build();

        assert_eq!(session.dir_name(), Some("fix-bug"));
    }

    #[test]
    fn session_with_pty_socket_round_trip() {
        let session = Session::builder()
            .path("/project/fix-bug")
            .branch("fix/api-bug")
            .prompt("fix the api bug")
            .pty_socket(Socket::new("/run/user/1000/komrade/abc.sock"))
            .build();

        let toml_str = toml::to_string_pretty(&session).unwrap();
        let deserialized: Session = toml::from_str(&toml_str).unwrap();
        assert_eq!(
            deserialized.pty_socket,
            Some(Socket::new("/run/user/1000/komrade/abc.sock"))
        );
    }

    #[test]
    fn session_without_pty_socket_deserializes() {
        let session = Session::builder()
            .path("/project/fix-bug")
            .branch("fix/api-bug")
            .build();

        let toml_str = toml::to_string_pretty(&session).unwrap();
        assert!(!toml_str.contains("pty_socket"));
        let deserialized: Session = toml::from_str(&toml_str).unwrap();
        assert_eq!(deserialized.pty_socket, None);
    }

    #[test]
    fn resolve_pty_socket_uses_persisted_value() {
        let session = Session::builder()
            .id("abc123")
            .path("/project/fix-bug")
            .branch("fix/api-bug")
            .pty_socket(Socket::new("/custom/path.sock"))
            .build();

        assert_eq!(
            session.resolve_pty_socket(),
            Socket::new("/custom/path.sock"),
        );
    }

    #[test]
    fn resolve_pty_socket_falls_back_to_derived() {
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", "/run/user/1000") };

        let session = Session::builder()
            .id("abc123")
            .path("/project/fix-bug")
            .branch("fix/api-bug")
            .build();

        assert_eq!(
            session.resolve_pty_socket(),
            Socket::new("/run/user/1000/komrade/abc123.sock"),
        );

        unsafe { std::env::remove_var("XDG_RUNTIME_DIR") };
    }

    #[test]
    fn test_session_short_path() {
        let session = Session::builder()
            .path("/home/user/git/project/worktree")
            .branch("fix/api-bug")
            .build();

        // First and last kept, middle shortened to first char
        assert_eq!(session.short_path(), "/home/u/g/p/worktree");
    }
}
