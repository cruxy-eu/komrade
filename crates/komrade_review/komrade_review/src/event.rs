//! What review tells without being asked, for whoever the composition root routes it to.

use crate::change::ChangeId;
use crate::source::SourceStatus;
use crate::vocabulary::{BranchName, CommitId, ForgeHost, PullRequestNumber, Timestamp};

/// Which head of a change: a change has one for each place that says which commit it is at.
///
/// Whoever follows the inbox or a change says which one counts as unread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChangeHead {
    /// The commit that a checkout on this machine has its branch at.
    Local,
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
    /// Review learned that a pull request of the change was merged, `at` that moment, with its head at `head`.
    /// It says so once for each: what was merged is in [`Changes::merged`](crate::Changes::merged) from then on.
    PullRequestMerged {
        change: ChangeId,
        pull_request: PullRequestNumber,
        head: CommitId,
        at: Timestamp,
    },
    /// What a merged pull request of the change is called and where it went is known now. It was merged before, and was
    /// kept by a build that did not keep this.
    MergeDescribed {
        change: ChangeId,
        pull_request: PullRequestNumber,
    },
    /// Something else is known of the pull request of the change that was not merged, whoever opened it: one was opened
    /// or closed, or is called otherwise. So a merged one may say what the change is now, or not any more.
    UnmergedChanged { change: ChangeId },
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
    /// Review's clone has the head `head` of the change now, and review counted its commits past my read mark.
    HeadFetched { change: ChangeId, head: CommitId },
    /// I read the change, up to the head `head`: the one I had on the screen.
    ChangeRead { change: ChangeId, head: CommitId },
    /// I took the read mark of the change away: every head of it is unread again.
    ChangeMarkedUnread { change: ChangeId },
}

impl ChangeHead {
    /// The other head.
    pub fn other(self) -> Self {
        match self {
            Self::Local => Self::Pushed,
            Self::Pushed => Self::Local,
        }
    }
}
