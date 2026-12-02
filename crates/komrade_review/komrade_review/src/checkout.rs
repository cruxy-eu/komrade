//! Checkouts: the worktrees of mine that have a branch of a repository checked out, and the sessions in them.

use std::path::PathBuf;

use komrade_kernel::{Repository, SessionId};

use crate::change::ChangeId;
use crate::vocabulary::{BranchName, ProjectLabel, Timestamp};

/// A branch of a repository that a worktree of mine has checked out.
///
/// A worktree without a branch, or of a clone whose remote names no repository, is no checkout,
/// so whoever hands one in has both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    /// The path of the worktree, which names the checkout.
    pub worktree: PathBuf,
    pub repository: Repository,
    pub branch: BranchName,
    /// What the worktree is called in its project, when it is in one. A label.
    pub project: Option<ProjectLabel>,
    /// The sessions that work in it. Labels.
    pub sessions: Vec<SessionId>,
    /// The branch a session of it was started from, when one is known.
    pub started_from: Option<BranchName>,
}

impl Checkout {
    /// The change of its branch: review joins a checkout to a change by this, and by nothing else.
    pub fn change(&self) -> ChangeId {
        ChangeId {
            repository: self.repository.clone(),
            branch: self.branch.clone(),
        }
    }
}

/// The checkouts as they were last stated, and the moment they were stated for.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatedCheckouts {
    as_of: Option<Timestamp>,
    checkouts: Vec<Checkout>,
}

impl StatedCheckouts {
    /// Takes the whole set as it was at `as_of`, by worktree.
    ///
    /// A set that is older than the one held is left out: it arrived late, and the newer one already said more.
    /// The same set twice is the same state.
    pub(crate) fn stated(&mut self, as_of: Timestamp, mut checkouts: Vec<Checkout>) {
        if self.as_of.is_some_and(|held| as_of < held) {
            return;
        }
        checkouts.sort_by(|one, other| one.worktree.cmp(&other.worktree));
        self.as_of = Some(as_of);
        self.checkouts = checkouts;
    }

    /// The moment the held set was stated for, once one was.
    pub(crate) fn as_of(&self) -> Option<Timestamp> {
        self.as_of
    }

    /// Every checkout, by worktree.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Checkout> {
        self.checkouts.iter()
    }
}
