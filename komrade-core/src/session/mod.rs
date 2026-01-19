mod matcher;
mod registry;
mod service;
mod tree;

pub use matcher::SessionMatcher;
pub use registry::{ListOpts, Registry, RegistryError};
pub use service::{SessionService, SessionServiceError};
pub use tree::{SessionNode, SessionTree};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use ulid::Ulid;

/// A komrade session representing a worktree with its associated context
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Session {
    /// Unique identifier (lowercase ULID)
    pub id: String,
    /// Path to the worktree directory
    pub path: PathBuf,
    /// Branch name checked out in this worktree
    pub branch: String,
    /// Original prompt/description used to create the session
    pub prompt: String,
    /// When the session was created
    pub created_at: DateTime<Utc>,
}

impl Session {
    /// Create a new session with a generated ULID
    pub fn new(path: PathBuf, branch: String, prompt: String) -> Self {
        Self {
            id: Ulid::new().to_string().to_lowercase(),
            path,
            branch,
            prompt,
            created_at: Utc::now(),
        }
    }

    /// Create a session with a specific ID (for testing or loading from file)
    pub fn with_id(
        id: String,
        path: PathBuf,
        branch: String,
        prompt: String,
        created_at: DateTime<Utc>,
    ) -> Self {
        Self {
            id,
            path,
            branch,
            prompt,
            created_at,
        }
    }

    /// Get the directory name (last component of path)
    pub fn dir_name(&self) -> Option<&str> {
        self.path.file_name().and_then(|n| n.to_str())
    }

    /// Get a short ID (last 8 characters - the random part of ULID)
    pub fn short_id(&self) -> &str {
        let len = self.id.len();
        &self.id[len.saturating_sub(8)..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_new_generates_ulid() {
        let session = Session::new(
            PathBuf::from("/project/fix-bug"),
            "fix/api-bug".to_string(),
            "fix the api bug".to_string(),
        );

        // ULID is 26 characters
        assert_eq!(session.id.len(), 26);
        // Should be lowercase
        assert_eq!(session.id, session.id.to_lowercase());
    }

    #[test]
    fn test_session_short_id() {
        let session = Session::new(
            PathBuf::from("/project/fix-bug"),
            "fix/api-bug".to_string(),
            "fix the api bug".to_string(),
        );

        assert_eq!(session.short_id().len(), 8);
    }

    #[test]
    fn test_session_dir_name() {
        let session = Session::new(
            PathBuf::from("/project/0.13/fix-bug"),
            "fix/api-bug".to_string(),
            "fix the api bug".to_string(),
        );

        assert_eq!(session.dir_name(), Some("fix-bug"));
    }
}
