//! What a source of checkouts states: the branches that its checkouts have.

use crate::change::ChangeId;
use crate::vocabulary::{BranchName, Timestamp};

/// A branch that a checkout has: the change that the checkout works on,
/// and the branch it is compared with, when its source knows one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatedBranch {
    pub change: ChangeId,
    pub base: Option<BranchName>,
}

/// Every branch that the checkouts of one source have, as they were at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchesStated {
    pub as_of: Timestamp,
    pub branches: Vec<StatedBranch>,
}

/// The branches of one source as they were last stated, and the moment they were stated for.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatedBranches {
    as_of: Option<Timestamp>,
    branches: Vec<StatedBranch>,
}

impl StatedBranches {
    /// Takes the whole set of the source.
    ///
    /// A set that is older than the one held is left out: it arrived late, and the newer one already said more.
    /// The same set twice is the same state.
    pub(crate) fn stated(&mut self, stated: BranchesStated) {
        if self.as_of.is_some_and(|held| stated.as_of < held) {
            return;
        }
        self.as_of = Some(stated.as_of);
        self.branches = stated.branches;
    }

    /// Every branch, in the order its source stated them.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &StatedBranch> {
        self.branches.iter()
    }
}
