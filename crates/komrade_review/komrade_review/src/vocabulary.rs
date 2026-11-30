//! The words of review that are values: each holds only what is valid, and names no forge.

use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

/// A moment in UTC, which the caller hands in: review never asks the system what time it is.
pub type Instant = chrono::DateTime<chrono::Utc>;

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

/// A commit, by the hash git gives it: 40 hexadecimal digits, or 64 in a repository that uses SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

impl fmt::Display for CommitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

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

/// The machine of a checkout, by the name it has in my fleet: `laptop`, `devbox`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MachineName(String);

/// What can be wrong with a [`MachineName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MachineNameError {
    #[error("a machine name is not empty")]
    Empty,
    #[error("a machine name has no space: `{name}`")]
    HasSpace { name: String },
}

impl MachineName {
    pub fn new(name: &str) -> Result<Self, MachineNameError> {
        if name.is_empty() {
            return Err(MachineNameError::Empty);
        }
        if name.chars().any(char::is_whitespace) {
            return Err(MachineNameError::HasSpace { name: name.into() });
        }
        Ok(Self(name.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for MachineName {
    type Err = MachineNameError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::new(name)
    }
}

impl fmt::Display for MachineName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a worktree is called in the project that holds it, as `cruxy/komrade/control-api`.
///
/// Review keeps it as a label, and joins nothing by it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectName(String);

impl ProjectName {
    pub fn new(name: &str) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProjectName {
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
    fn a_commit_is_a_whole_hash_in_lower_case() {
        let sha1 = "4BE1C07".repeat(5) + "00000";
        assert_eq!(CommitId::new(&sha1).unwrap().as_str(), sha1.to_lowercase());
        assert!(CommitId::new(&"a".repeat(64)).is_ok());
        assert!(CommitId::new("4be1c07").is_err());
        assert!(CommitId::new(&"g".repeat(40)).is_err());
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
