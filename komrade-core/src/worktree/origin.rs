use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

const ORIGIN_FILE: &str = ".komrade.local.toml";

#[derive(Error, Debug)]
pub enum OriginError {
    #[error("Failed to read origin file: {0}")]
    ReadError(#[from] std::io::Error),
    #[error("Failed to parse origin file: {0}")]
    ParseError(#[from] toml::de::Error),
    #[error("Failed to serialize origin: {0}")]
    SerializeError(#[from] toml::ser::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeOrigin {
    /// Session ID (lowercase ULID)
    pub id: String,
    pub origin: Origin,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Origin {
    /// The branch this session was created from
    pub branch: String,
    /// Relative path to the source session (e.g., "../main")
    pub worktree: Option<String>,
}

impl WorktreeOrigin {
    pub fn new(id: impl Into<String>, branch: impl Into<String>, worktree: Option<String>) -> Self {
        Self {
            id: id.into(),
            origin: Origin {
                branch: branch.into(),
                worktree,
            },
        }
    }

    /// Read origin info from a worktree directory
    pub fn read(worktree_path: &Path) -> Result<Option<Self>, OriginError> {
        let path = worktree_path.join(ORIGIN_FILE);
        if !path.exists() {
            return Ok(None);
        }

        let content = std::fs::read_to_string(&path)?;
        let origin: WorktreeOrigin = toml::from_str(&content)?;
        Ok(Some(origin))
    }

    /// Write origin info to a worktree directory
    pub fn write(&self, worktree_path: &Path) -> Result<(), OriginError> {
        let path = worktree_path.join(ORIGIN_FILE);
        let content = toml::to_string_pretty(self)?;
        std::fs::write(&path, content)?;
        Ok(())
    }

    /// Get the parent directory where siblings should be created
    pub fn sibling_dir(&self, current_worktree: &Path) -> PathBuf {
        current_worktree
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| current_worktree.to_path_buf())
    }
}

/// Try to compute a relative path from `from` to `to`
pub fn relative_path(from: &Path, to: &Path) -> Option<String> {
    // Simple implementation: if they share a parent, use ../name
    let from_parent = from.parent()?;
    let to_parent = to.parent()?;

    if from_parent == to_parent {
        // Siblings
        let to_name = to.file_name()?.to_str()?;
        Some(format!("../{}", to_name))
    } else if to_parent == from.parent()?.parent()? {
        // to is parent's sibling
        let to_name = to.file_name()?.to_str()?;
        Some(format!("../../{}", to_name))
    } else {
        // Fall back to absolute
        to.to_str().map(|s| s.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_relative_path_siblings() {
        let from = PathBuf::from("/project/0.13/feature-a");
        let to = PathBuf::from("/project/0.13/main");
        assert_eq!(relative_path(&from, &to), Some("../main".to_string()));
    }

    #[test]
    fn test_worktree_origin_serialization() {
        let origin = WorktreeOrigin::new(
            "01aryz6s41tsp7tt7k0k5ks1ks",
            "release/0.13",
            Some("../main".to_string()),
        );
        let toml_str = toml::to_string_pretty(&origin).unwrap();
        let expected = r#"id = "01aryz6s41tsp7tt7k0k5ks1ks"

[origin]
branch = "release/0.13"
worktree = "../main"
"#;
        assert_eq!(toml_str, expected);
    }

    #[test]
    fn test_worktree_origin_serialization_without_worktree() {
        let origin = WorktreeOrigin::new("01aryz6s41tsp7tt7k0k5ks1ks", "main", None);
        let toml_str = toml::to_string_pretty(&origin).unwrap();
        let expected = r#"id = "01aryz6s41tsp7tt7k0k5ks1ks"

[origin]
branch = "main"
"#;
        assert_eq!(toml_str, expected);
    }

    #[test]
    fn test_sibling_dir() {
        let origin = WorktreeOrigin::new("01aryz6s41tsp7tt7k0k5ks1ks", "main", None);
        let current = PathBuf::from("/project/0.13/feature-a");
        assert_eq!(origin.sibling_dir(&current), PathBuf::from("/project/0.13"));
    }
}
