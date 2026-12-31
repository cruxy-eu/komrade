//! What a source of checkouts states: the branches that its checkouts have, and the commit each is at.

use crate::change::ChangeId;
use crate::event::KnownSince;
use crate::pull_request::FetchSource;
use crate::vocabulary::{BranchName, CommitId, Timestamp};

/// A branch that a checkout has: the change that the checkout works on,
/// the branch it is compared with, when its source knows one, and the commit the checkout has it at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatedBranch {
    pub change: ChangeId,
    pub base: Option<BranchName>,
    /// The local head of the change, when the source read it.
    pub head: Option<LocalHead>,
}

/// The commit that a checkout on this machine has its branch at: the local head of its change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalHead {
    pub commit: CommitId,
    /// The date of the commit.
    pub at: Timestamp,
    /// Where git finds it: the git directory of the clone of the checkout, and the ref of its branch.
    /// Fetching from there needs no network.
    pub source: FetchSource,
}

/// How far a source of checkouts is with looking for them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Looked {
    /// Not everywhere yet: it did not look in this run, or looks in a new place. So a checkout that was there all along
    /// may still come, and one that is missing may be there.
    #[default]
    NotEverywhere,
    /// Everywhere it could, and one place cannot be read. One that is missing may be there, and one that comes is new.
    WhereItCould,
    Everywhere,
}

/// Every branch that the checkouts of one source have, as they were at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchesStated {
    pub as_of: Timestamp,
    pub looked: Looked,
    pub branches: Vec<StatedBranch>,
}

/// The branches of one source as they were last stated, and the moment they were stated for.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatedBranches {
    as_of: Option<Timestamp>,
    looked: Looked,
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
        self.looked = stated.looked;
        self.branches = stated.branches;
    }

    /// How far its source looked for what is held.
    pub(crate) fn looked(&self) -> Looked {
        self.looked
    }

    /// Since when a change is known that comes with `next`. It is news only when the source had looked wherever it could
    /// before, and has since: what it finds as it goes on looking was there, and so was what it finds in a place that can
    /// be read again.
    pub(crate) fn news_since(&self, next: &BranchesStated) -> KnownSince {
        match (self.looked, next.looked) {
            (Looked::Everywhere, Looked::Everywhere | Looked::WhereItCould)
            | (Looked::WhereItCould, Looked::WhereItCould) => KnownSince::ThisRun,
            (Looked::NotEverywhere, _)
            | (Looked::Everywhere | Looked::WhereItCould, Looked::NotEverywhere)
            | (Looked::WhereItCould, Looked::Everywhere) => KnownSince::BeforeTheStart,
        }
    }

    /// Every branch, in the order its source stated them.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &StatedBranch> {
        self.branches.iter()
    }
}
