//! What names a commit.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A commit, by the hash git gives it: 40 hexadecimal digits, or 64 in a repository that uses SHA-256.
/// With `serde` it is that text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommitId(String);

/// What can be wrong with a [`CommitId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommitIdError {
    #[error("a commit is 40 or 64 hexadecimal digits: `{id}`")]
    NotAHash { id: String },
}

impl CommitId {
    pub fn new(id: &str) -> Result<Self, CommitIdError> {
        let is_hash =
            matches!(id.len(), 40 | 64) && id.chars().all(|digit| digit.is_ascii_hexdigit());
        if !is_hash {
            return Err(CommitIdError::NotAHash { id: id.into() });
        }
        Ok(Self(id.to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for CommitId {
    type Err = CommitIdError;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::new(id)
    }
}

impl TryFrom<String> for CommitId {
    type Error = CommitIdError;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        id.parse()
    }
}

impl From<CommitId> for String {
    fn from(id: CommitId) -> Self {
        id.0
    }
}

impl fmt::Display for CommitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_is_a_whole_hash_in_lower_case() {
        let sha1 = "4BE1C07".repeat(5) + "00000";
        assert_eq!(CommitId::new(&sha1).unwrap().as_str(), sha1.to_lowercase());
        assert!(CommitId::new(&"a".repeat(64)).is_ok());
        assert!(CommitId::new("4be1c07").is_err());
        assert!(CommitId::new(&"g".repeat(40)).is_err());
    }

    #[test]
    fn a_commit_is_its_hash_in_json() {
        let commit = CommitId::new(&"a1".repeat(20)).unwrap();

        let json = serde_json::to_string(&commit).unwrap();

        assert_eq!(json, format!("\"{commit}\""));
        assert_eq!(serde_json::from_str::<CommitId>(&json).unwrap(), commit);
        assert!(serde_json::from_str::<CommitId>("\"a1\"").is_err());
    }
}
