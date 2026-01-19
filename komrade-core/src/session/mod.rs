mod matcher;
mod registry;
mod service;
mod tree;

pub use matcher::SessionMatch;
pub use registry::{ListOpts, Registry, RegistryError};
pub use service::{SessionService, SessionServiceError};
pub use tree::{SessionNode, SessionTree};

use chrono::{DateTime, Utc};
use nanoid::nanoid;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const ID_ALPHABET: [char; 36] = [
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i',
    'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's', 't', 'u', 'v', 'w', 'x', 'y', 'z',
];

/// A komrade session representing a worktree with its associated context
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Session {
    /// Unique identifier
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
    /// Create a new session with a generated nanoid
    pub fn new(path: PathBuf, branch: String, prompt: String) -> Self {
        Self {
            id: nanoid!(21, &ID_ALPHABET),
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

    /// Get a short ID (first 8 characters)
    pub fn short_id(&self) -> &str {
        &self.id[..8.min(self.id.len())]
    }

    /// Check if the session is stale (worktree no longer exists)
    pub fn is_stale(&self) -> bool {
        !self.path.exists()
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_new_generates_nanoid() {
        let session = Session::new(
            PathBuf::from("/project/fix-bug"),
            "fix/api-bug".to_string(),
            "fix the api bug".to_string(),
        );

        // nanoid is 21 characters
        assert_eq!(session.id.len(), 21);
        // Should be lowercase alphanumeric only
        assert!(
            session
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        );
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

    #[test]
    fn test_session_short_path() {
        let session = Session::new(
            PathBuf::from("/home/user/git/project/worktree"),
            "fix/api-bug".to_string(),
            "fix the api bug".to_string(),
        );

        // First and last kept, middle shortened to first char
        assert_eq!(session.short_path(), "/home/u/g/p/worktree");
    }
}
