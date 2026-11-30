//! Checkouts, and what git knows of each.

use std::fmt;
use std::path::PathBuf;

use komrade_kernel::{MachineName, Repository, SessionId};

use crate::change::ChangeId;
use crate::vocabulary::{BranchName, CommitId, DiffState, ProjectLabel};

/// A checkout, by the machine and the worktree it is on.
///
/// A path names nothing outside its machine, so the two are one identifier.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CheckoutId {
    pub machine: MachineName,
    pub worktree: PathBuf,
}

impl fmt::Display for CheckoutId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.machine, self.worktree.display())
    }
}

/// A branch of a repository that a worktree somewhere in my fleet has checked out.
///
/// A worktree without a branch, or of a clone without a remote, is no checkout,
/// so whoever hands one in has both.
/// A session counts as a checkout of its branch, also while its worktree is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    pub machine: MachineName,
    pub worktree: PathBuf,
    pub repository: Repository,
    pub branch: BranchName,
    /// What the worktree is called in its project, when it is in one. A label.
    pub project: Option<ProjectLabel>,
    /// The session that works in it, when there is one. A label.
    pub session: Option<SessionId>,
    /// The branch the session was started from, when it is known.
    pub started_from: Option<BranchName>,
}

impl Checkout {
    pub fn id(&self) -> CheckoutId {
        CheckoutId {
            machine: self.machine.clone(),
            worktree: self.worktree.clone(),
        }
    }

    /// The change of its branch: review joins a checkout to a change by this, and by nothing else.
    pub fn change(&self) -> ChangeId {
        ChangeId {
            repository: self.repository.clone(),
            branch: self.branch.clone(),
        }
    }
}

/// What git knows of one checkout, as git's side last read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutState {
    /// The branch it is compared with.
    pub base: BranchName,
    /// The commit the branch is at.
    pub head_commit: CommitId,
    /// How many commits it has that its base has not.
    pub ahead: u32,
    /// How many of those are not on the forge: all of them when the branch was never pushed.
    pub unpushed: u32,
    /// Whether the work tree holds changes that are in no commit, new files that git does not ignore included.
    pub uncommitted: bool,
    /// The hash of its whole diff, taken from the merge base.
    pub diff: DiffState,
}

impl CheckoutState {
    /// Whether its diff holds nothing: no commit ahead, and nothing uncommitted.
    pub fn is_empty(&self) -> bool {
        self.ahead == 0 && !self.uncommitted
    }
}

/// A checkout that git's side is to look at, with the base to compare it with.
///
/// The base is the one of the pull request of its branch when a forge knows one,
/// and the branch the session was started from otherwise.
/// Without either, git's side compares with the default branch of the clone.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WatchedCheckout {
    pub checkout: CheckoutId,
    pub base: Option<BranchName>,
}

/// The state that git's side read of one checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalChange {
    pub checkout: CheckoutId,
    pub state: CheckoutState,
}
