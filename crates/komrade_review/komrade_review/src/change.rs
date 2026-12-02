//! A change: the work on one branch of one repository, as its pull request shows it.

use std::fmt;

use komrade_kernel::Repository;

use crate::pull_request::PullRequestSummary;
use crate::vocabulary::{BranchName, CommitId};

/// A change, by its repository and its branch. It is the same on every machine.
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

/// A change with what a forge knows of it: the summary of its pull request.
///
/// Its pull request is in its repository and has its branch as head, and its base is another branch than its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    id: ChangeId,
    pull_request: PullRequestSummary,
}

impl Change {
    /// The change of the head branch of a pull request.
    ///
    /// A pull request from a fork has its head branch in another repository, and is no change.
    /// Neither is one whose base is its own head branch.
    pub(crate) fn of(pull_request: PullRequestSummary) -> Option<Self> {
        if pull_request.from_fork || pull_request.base == pull_request.head {
            return None;
        }
        Some(Self {
            id: ChangeId {
                repository: pull_request.repository.clone(),
                branch: pull_request.head.clone(),
            },
            pull_request,
        })
    }

    pub fn id(&self) -> &ChangeId {
        &self.id
    }

    /// The branch it is compared with: the base of its pull request.
    pub fn base(&self) -> &BranchName {
        &self.pull_request.base
    }

    /// What its forge last said of its pull request.
    pub fn pull_request(&self) -> &PullRequestSummary {
        &self.pull_request
    }

    /// The commit it is at, as its forge has it.
    pub fn head_commit(&self) -> &CommitId {
        &self.pull_request.head_commit
    }
}
