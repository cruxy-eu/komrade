//! What review tells without being asked, for whoever the composition root routes it to.

use crate::change::ChangeId;
use crate::source::SourceStatus;
use crate::vocabulary::{BranchName, CommitId, ForgeHost, PullRequestNumber, Timestamp};

/// Which head of a change: a change has one for each place that says which commit it is at.
///
/// The pushed head is the one there is until review hears which commit a checkout has its branch at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChangeHead {
    /// The head commit of its pull request, as its forge has it.
    Pushed,
}

/// Something that happened to a change, or to a forge that changes are learned from.
///
/// Each says that something happened, and whoever wants more reads it from review.
/// A moment in one is when it happened in the world, and never when review heard of it.
/// None names a row, a group or an item: those are words of the inbox, which review does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewEvent {
    /// The change is known now: a checkout has its branch, or a forge has an open pull request of it.
    ChangeAppeared { change: ChangeId },
    /// One of the heads of the change is at another commit, since `at`.
    ChangeMoved {
        change: ChangeId,
        head: ChangeHead,
        commit: CommitId,
        at: Timestamp,
    },
    /// What a forge says of the pull request of the change changed: it came, it went, it is another,
    /// or its forge says something else of it. `at` is when its forge says it last changed, and `None` when it went.
    PullRequestChanged {
        change: ChangeId,
        pull_request: Option<PullRequestNumber>,
        at: Option<Timestamp>,
    },
    /// The change is compared with another branch now, or with none that anyone knows, so a stack may have moved.
    BaseChanged {
        change: ChangeId,
        base: Option<BranchName>,
    },
    /// The change is not known any more: no checkout has its branch, and no forge an open pull request of it.
    ChangeLeft { change: ChangeId },
    /// How current the forge of `host` is changed: it delivered, or it could not be asked.
    ForgeStatusChanged {
        host: ForgeHost,
        status: SourceStatus,
    },
}
