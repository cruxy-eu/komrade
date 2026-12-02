//! The words of review that are values: each holds only what is valid, and names no forge.

use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

use komrade_kernel::Repository;

/// A moment on the wall clock, in UTC, which the caller hands in: review never asks the system what time it is.
///
/// It is not a monotonic instant: it is what review remembers and shows, such as when a forge last answered.
pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// The host of a forge, as `github.com`: what names a forge in review.
///
/// Case does not matter, so it is held in lowercase, as the host of a [`Repository`] is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ForgeHost(String);

/// What can be wrong with a [`ForgeHost`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgeHostError {
    #[error("the host of a forge is not empty")]
    Empty,
    #[error("the host of a forge has no space and no slash: `{host}`")]
    NotAHost { host: String },
}

impl ForgeHost {
    pub fn new(host: &str) -> Result<Self, ForgeHostError> {
        if host.is_empty() {
            return Err(ForgeHostError::Empty);
        }
        if host.chars().any(|part| part.is_whitespace() || part == '/') {
            return Err(ForgeHostError::NotAHost { host: host.into() });
        }
        Ok(Self(host.to_lowercase()))
    }

    /// The host of the forge that a repository is on.
    pub fn of(repository: &Repository) -> Self {
        Self(repository.host().to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ForgeHost {
    type Err = ForgeHostError;

    fn from_str(host: &str) -> Result<Self, Self::Err> {
        Self::new(host)
    }
}

impl fmt::Display for ForgeHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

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

/// Declares a name that a source of the inbox chose for something it states: any text, which stays the same
/// for as long as the thing is the same. Review compares it, and reads nothing in it.
macro_rules! chosen_name {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            pub fn new(name: &str) -> Self {
                Self(name.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

chosen_name! {
    /// What names a source of the inbox, as `sessions` or `github.com`.
    SourceId
}

chosen_name! {
    /// What names a group of the inbox, as `project:cruxy/komrade`. The source of its rows chose it.
    GroupId
}

chosen_name! {
    /// What names a row of the inbox, as `worktree:/work/widgets/one`. Its source chose it,
    /// and no two rows of the inbox have the same.
    RowId
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_of_a_forge_is_one_name_in_lower_case() {
        assert_eq!(ForgeHost::new(""), Err(ForgeHostError::Empty));
        assert!(matches!(
            ForgeHost::new("example.com/acme"),
            Err(ForgeHostError::NotAHost { .. })
        ));
        assert!(matches!(
            ForgeHost::new("example com"),
            Err(ForgeHostError::NotAHost { .. })
        ));
        let repository: Repository = "Example.com/acme/widgets".parse().unwrap();
        assert_eq!(
            ForgeHost::new("Example.COM").unwrap(),
            ForgeHost::of(&repository)
        );
        assert_eq!(ForgeHost::of(&repository).as_str(), "example.com");
    }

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
