//! What a branch is called.

use std::fmt;
use std::str::FromStr;

/// A branch of a repository, as `feature/review/104-control`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BranchName(String);

/// What can be wrong with a [`BranchName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BranchNameError {
    #[error("a branch name is not empty")]
    Empty,
    #[error("a branch name has no space: `{name}`")]
    HasSpace { name: String },
}

impl BranchName {
    pub fn new(name: &str) -> Result<Self, BranchNameError> {
        if name.is_empty() {
            return Err(BranchNameError::Empty);
        }
        if name.chars().any(char::is_whitespace) {
            return Err(BranchNameError::HasSpace { name: name.into() });
        }
        Ok(Self(name.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for BranchName {
    type Err = BranchNameError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::new(name)
    }
}

impl fmt::Display for BranchName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
