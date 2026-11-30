//! A change: the work on one branch of one repository, known from git, from a forge, or from both.

use std::fmt;

use komrade_kernel::Repository;

use crate::checkout::{Checkout, CheckoutState};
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

/// A change with its two sides: what git knows from its checkouts, and what a forge knows of its pull request.
///
/// It has a checkout, a pull request, or both.
/// Every checkout names its repository and its branch, its pull request has its branch as head,
/// and its base is another branch than its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    id: ChangeId,
    base: BranchName,
    local: Option<CheckoutState>,
    pull_request: Option<PullRequestSummary>,
    checkouts: Vec<Checkout>,
}

impl Change {
    /// Joins the checkouts of a branch, each with what git last said of it, and the pull request a forge knows for it.
    ///
    /// The result is no change when no side makes one:
    /// a checkout counts once git said that its branch is not its own base and that its diff holds something,
    /// and a pull request of the branch counts whatever its diff holds.
    /// A pull request from a fork is of another repository, and does not count.
    pub(crate) fn join(
        id: ChangeId,
        checkouts: Vec<(Checkout, Option<CheckoutState>)>,
        pull_request: Option<PullRequestSummary>,
    ) -> Option<Self> {
        let checkouts: Vec<_> = checkouts
            .into_iter()
            .filter(|(checkout, _)| checkout.change() == id)
            .collect();
        let pull_request =
            pull_request.filter(|pr| !pr.from_fork && pr.head == id.branch && pr.base != id.branch);
        let local = checkouts
            .iter()
            .filter_map(|(_, state)| state.as_ref())
            .filter(|state| state.base != id.branch)
            .max_by(|one, other| {
                (one.ahead, one.uncommitted).cmp(&(other.ahead, other.uncommitted))
            })
            .cloned();
        let base = match (&pull_request, &local) {
            (Some(pr), _) => pr.base.clone(),
            (None, Some(state)) if !state.is_empty() => state.base.clone(),
            (None, _) => return None,
        };
        Some(Self {
            id,
            base,
            local,
            pull_request,
            checkouts: checkouts
                .into_iter()
                .map(|(checkout, _)| checkout)
                .collect(),
        })
    }

    pub fn id(&self) -> &ChangeId {
        &self.id
    }

    /// The branch it is compared with: its pull request's base when a forge knows one, and the base git found otherwise.
    pub fn base(&self) -> &BranchName {
        &self.base
    }

    /// Git's side: the state of the checkout that is furthest ahead, when one was read.
    pub fn local(&self) -> Option<&CheckoutState> {
        self.local.as_ref()
    }

    /// The forge's side: the summary of its pull request, when a forge knows one.
    pub fn pull_request(&self) -> Option<&PullRequestSummary> {
        self.pull_request.as_ref()
    }

    /// Every checkout of its branch, in my fleet.
    pub fn checkouts(&self) -> &[Checkout] {
        &self.checkouts
    }

    /// The commit it is at: the checkout's when git read one, and the forge's otherwise.
    pub fn head_commit(&self) -> Option<&CommitId> {
        self.local
            .as_ref()
            .map(|state| &state.head_commit)
            .or(self.pull_request.as_ref().map(|pr| &pr.head_commit))
    }
}
