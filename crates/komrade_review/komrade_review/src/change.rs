//! A change: the work on one branch of one repository, as my checkouts and its pull request show it.

use std::fmt;

use komrade_kernel::Repository;

use crate::checkout::Checkout;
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

/// A change: the checkouts of its branch, and the pull request of that branch when a forge delivered one.
///
/// It has a checkout at least: a pull request alone makes no change.
/// Its pull request is in its repository and has its branch as head, and its base is another branch than its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    id: ChangeId,
    base: Option<BranchName>,
    pull_request: Option<PullRequestSummary>,
    checkouts: Vec<Checkout>,
}

impl Change {
    /// Joins the checkouts of a branch and the pull request that a forge knows for it.
    ///
    /// The result is no change without a checkout of the branch.
    /// A pull request from a fork has its head branch in another repository, and does not count.
    /// Neither does one whose base is its own head branch.
    pub(crate) fn join(
        id: ChangeId,
        checkouts: Vec<Checkout>,
        pull_request: Option<PullRequestSummary>,
    ) -> Option<Self> {
        let checkouts: Vec<Checkout> = checkouts
            .into_iter()
            .filter(|checkout| checkout.change() == id)
            .collect();
        if checkouts.is_empty() {
            return None;
        }
        let pull_request = pull_request.filter(|pr| Self::is_of(&id, pr));
        let started_from = checkouts
            .iter()
            .filter_map(|checkout| checkout.started_from.as_ref())
            .find(|started_from| **started_from != id.branch);
        let base = match &pull_request {
            Some(pr) => Some(pr.base.clone()),
            None => started_from.cloned(),
        };
        Some(Self {
            id,
            base,
            pull_request,
            checkouts,
        })
    }

    /// Whether `pull_request` is the one of the change `id`, as far as the pull request itself says.
    pub(crate) fn is_of(id: &ChangeId, pull_request: &PullRequestSummary) -> bool {
        !pull_request.from_fork
            && pull_request.repository == id.repository
            && pull_request.head == id.branch
            && pull_request.base != id.branch
    }

    pub fn id(&self) -> &ChangeId {
        &self.id
    }

    /// The branch it is compared with: the base of its pull request when a forge knows one,
    /// and the branch a session of it was started from otherwise. Unknown without either.
    pub fn base(&self) -> Option<&BranchName> {
        self.base.as_ref()
    }

    /// What its forge last said of its pull request, when it has one.
    pub fn pull_request(&self) -> Option<&PullRequestSummary> {
        self.pull_request.as_ref()
    }

    /// Every checkout of its branch, by worktree. There is one at least.
    pub fn checkouts(&self) -> &[Checkout] {
        &self.checkouts
    }

    /// The commit it is at, as its forge has it. Unknown without a pull request: review reads no worktree.
    pub fn head_commit(&self) -> Option<&CommitId> {
        self.pull_request.as_ref().map(|pr| &pr.head_commit)
    }
}
