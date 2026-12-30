//! The words of review that are values: each holds only what is valid, and names no forge.

use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

pub use komrade_kernel::{
    BranchName, BranchNameError, CommitId, CommitIdError, ForgeHost, ForgeHostError,
};

/// A moment on the wall clock, in UTC, which the caller hands in: review never asks the system what time it is.
///
/// It is not a monotonic instant: it is what review remembers and shows, such as when a forge last answered.
pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// What a change holds at one moment: a hash of its whole diff, in hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiffState(String);

/// What can be wrong with a [`DiffState`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiffStateError {
    #[error("the state of a diff is a hash in hexadecimal digits: `{state}`")]
    NotAHash { state: String },
}

impl DiffState {
    pub fn new(state: &str) -> Result<Self, DiffStateError> {
        if state.is_empty() || !state.chars().all(|digit| digit.is_ascii_hexdigit()) {
            return Err(DiffStateError::NotAHash {
                state: state.into(),
            });
        }
        Ok(Self(state.to_ascii_lowercase()))
    }

    /// The state that `patches` are, one for each file of the diff.
    pub(crate) fn of(patches: &[String]) -> Self {
        let mut hasher = blake3::Hasher::new();
        for patch in patches {
            // With its length, so that no two diffs run into the same text.
            hasher.update(&(patch.len() as u64).to_le_bytes());
            hasher.update(patch.as_bytes());
        }
        Self(hasher.finalize().to_hex().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for DiffState {
    type Err = DiffStateError;

    fn from_str(state: &str) -> Result<Self, Self::Err> {
        Self::new(state)
    }
}

impl fmt::Display for DiffState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a forge calls a pull request, within one repository: `#104`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PullRequestNumber(NonZeroU64);

/// What can be wrong with a [`PullRequestNumber`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PullRequestNumberError {
    #[error("a pull request number starts at 1")]
    Zero,
}

impl PullRequestNumber {
    pub fn new(number: u64) -> Result<Self, PullRequestNumberError> {
        NonZeroU64::new(number)
            .map(Self)
            .ok_or(PullRequestNumberError::Zero)
    }

    pub fn get(self) -> u64 {
        self.0.get()
    }
}

impl TryFrom<u64> for PullRequestNumber {
    type Error = PullRequestNumberError;

    fn try_from(number: u64) -> Result<Self, Self::Error> {
        Self::new(number)
    }
}

impl fmt::Display for PullRequestNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// What names a source that review learns of changes from: a source of checkouts, as `sessions`,
/// or a forge, as `github.com`. Review compares it, and reads nothing in it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceId(String);

impl SourceId {
    pub fn new(name: &str) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_name_has_no_space() {
        assert_eq!(BranchName::new(""), Err(BranchNameError::Empty));
        assert!(matches!(
            BranchName::new("feature/two words"),
            Err(BranchNameError::HasSpace { .. })
        ));
        assert_eq!(
            BranchName::new("feature/one").unwrap().as_str(),
            "feature/one"
        );
    }

    #[test]
    fn a_diff_state_is_a_hash() {
        assert!(DiffState::new("c51f").is_ok());
        assert!(DiffState::new("").is_err());
        assert!(DiffState::new("not-a-hash").is_err());
    }

    #[test]
    fn a_pull_request_number_starts_at_one() {
        assert_eq!(PullRequestNumber::new(0), Err(PullRequestNumberError::Zero));
        assert_eq!(PullRequestNumber::new(104).unwrap().to_string(), "#104");
    }
}
