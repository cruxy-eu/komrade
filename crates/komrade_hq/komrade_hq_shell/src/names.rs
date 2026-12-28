//! What names the things that more than one feature speaks of: a row, a change, a pull request, a file of a change.
//!
//! A feature tells another of a thing by its name here, so that an event says what it carries, and two features
//! that name the same thing hold the same value.

use std::fmt;

use komrade_kernel::Repository;

/// What names a row of the inbox, as review states it. It stays the same while the row is in the inbox, and no two
/// rows have the same.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RowId(String);

impl RowId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What names a pull request anywhere: its repository, and the number its forge gave it there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PullRequestRef {
    pub repository: Repository,
    pub number: u64,
}

impl fmt::Display for PullRequestRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", self.repository, self.number)
    }
}

/// What names a change anywhere: its repository and its branch, as the row that names it says them.
///
/// The pull request of a change is no part of its name: a change has one or none, and stays the same change.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChangeRef {
    pub repository: Repository,
    pub branch: String,
}

impl fmt::Display for ChangeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.repository, self.branch)
    }
}

/// How the worktrees of a workspace are in its directory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WorkspaceLayout {
    /// The directory is the one worktree. So it is for a worktree in no workspace.
    #[default]
    IsWorktree,
    /// It holds a worktree for each repository, under the name of that, also while it has one of the several of its
    /// project.
    HoldsWorktrees,
}

/// A worktree of a row, as the row states it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownWorktree {
    /// Where it is on the machine of the daemon.
    pub path: String,
    /// The change of the branch that it has checked out, when the row names one.
    pub change: Option<ChangeRef>,
}

/// What names a file of a change: its path in the repository after the change, and the path it had when the change
/// removed it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FilePath(String);

impl FilePath {
    pub fn new(path: impl Into<String>) -> Self {
        Self(path.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FilePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pull_request_is_written_as_its_repository_and_its_number() {
        let pull_request = PullRequestRef {
            repository: "example.com/acme/widgets".parse().unwrap(),
            number: 12,
        };

        assert_eq!(pull_request.to_string(), "example.com/acme/widgets#12");
    }

    #[test]
    fn a_row_and_a_file_are_named_by_the_text_they_were_made_of() {
        assert_eq!(
            RowId::new("worktree:/work/one").as_str(),
            "worktree:/work/one"
        );
        assert_eq!(FilePath::new("src/lib.rs").to_string(), "src/lib.rs");
    }
}
