//! A change: the work on one branch of one repository.

use std::fmt;

use komrade_kernel::Repository;

use crate::vocabulary::BranchName;

/// A change, by its repository and its branch. It is the same on every machine.
///
/// It is what a pull request, a diff, a mark and a review hang off, and what joins a row of the inbox to them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChangeId {
    pub repository: Repository,
    pub branch: BranchName,
}

impl fmt::Display for ChangeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.repository, self.branch)
    }
}
