//! What review tells without being asked, for whoever the composition root routes it to.

use crate::asked::ForgeAsked;
use crate::change::ChangeId;
use crate::commits::CommitRange;
use crate::pull_request::CheckCounts;
use crate::review_log::{ReviewId, Verdict};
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

/// Since when something is known that review says is known now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownSince {
    /// It is no news: the archive kept it, or whoever said it is only now saying for the first time what there is.
    /// That is a source of checkouts while it did not [look everywhere](crate::Looked), also in a place that is new to
    /// it, and the first delivery of a forge of which nothing was kept.
    BeforeTheStart,
    /// It came while this run knew what there was before, or while no daemon ran and the archive knew it.
    ///
    /// Of a merge: it was merged after this run started, whenever its branch became known, or a forge named its pull
    /// request as open, in this run or in what the archive kept, whatever the clocks say. One that this run said already is known since before, too.
    ThisRun,
}

/// What became of an open pull request from the branch of a change.
///
/// Of several things at once it is the first of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestNews {
    /// It is open now, and was not among the open ones before.
    Came {
        number: PullRequestNumber,
        known: KnownSince,
    },
    /// It is not among the open ones that concern me any more. Whether it was merged is said apart. When another one is
    /// open from the same branch, that one is the change's from now on.
    Went { number: PullRequestNumber },
    /// One check of its head failed, others may be `running` still, or every one ended and none failed; and that was not
    /// so before of this head. It is said again when a check ran again. The end of the others after one failed is
    /// [`Edited`](Self::Edited).
    ChecksEnded {
        number: PullRequestNumber,
        checks: CheckCounts,
    },
    /// Its forge says something else of it: its title, its base, a count of its checks, or only when it last changed.
    Edited { number: PullRequestNumber },
}

/// Something that happened to a change, or to a forge that changes are learned from.
///
/// Each says that something happened, and whoever wants more reads it from review.
/// A moment in one is when it happened in the world, and never when review heard of it.
/// None names a row, a group or an item: those are words of the inbox, which review does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewEvent {
    /// The change is known now: a checkout has its branch, or a forge has an open pull request of it.
    ///
    /// Of one that is known since [this run](KnownSince::ThisRun), the pull request that it came with is said after it.
    ChangeAppeared { change: ChangeId, known: KnownSince },
    /// One of the heads of the change is at another commit, since `at`. It was at `from`, which is `None` when the
    /// change had no such head until now: nothing moved then.
    ChangeMoved {
        change: ChangeId,
        head: ChangeHead,
        from: Option<CommitId>,
        commit: CommitId,
        at: Timestamp,
    },
    /// What a forge says of a pull request from the branch of the change changed, as `news` says: of the change's own,
    /// or of another one that is open into another base. `at` is when its forge says it last changed, and `None` when it
    /// went.
    PullRequestChanged {
        change: ChangeId,
        news: PullRequestNews,
        at: Option<Timestamp>,
    },
    /// Review learned that a pull request of the change was merged, `at` that moment, with its head at `head`.
    /// It says so once for each: what was merged is in [`Changes::merged`](crate::Changes::merged) from then on.
    PullRequestMerged {
        change: ChangeId,
        pull_request: PullRequestNumber,
        head: CommitId,
        at: Timestamp,
        known: KnownSince,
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
    ///
    /// It is said once every source of checkouts [looked everywhere](crate::Looked): before that a checkout may be there
    /// that was not found yet. A change that is known again by then never left, and does not appear again.
    ChangeLeft { change: ChangeId },
    /// How current the forge of `host` is changed: it delivered, or it could not be asked.
    ForgeStatusChanged {
        host: ForgeHost,
        status: SourceStatus,
    },
    /// A forge was asked something, which cost what it says. It says nothing of any change.
    ForgeAsked(ForgeAsked),
    /// Review's clone has the head `head` of the change now, and review counted its commits past my read mark.
    HeadFetched { change: ChangeId, head: CommitId },
    /// Review counted the commits of the head `head` past my read mark, and fetched nothing for it: a clone was asked
    /// when I read the change.
    HeadCounted { change: ChangeId, head: CommitId },
    /// I read the change, up to the head `head`: the one I had on the screen.
    ChangeRead { change: ChangeId, head: CommitId },
    /// I took the read mark of the change away: every head of it is unread again.
    ChangeMarkedUnread { change: ChangeId },
    /// I looked through the change as `seen` has it: the head I had on the screen, and the commit it was compared with.
    ChangeSeen { change: ChangeId, seen: CommitRange },
    /// I took the seen mark of the change away, which was at `seen`: everything in it is new again.
    ChangeMarkedUnseen { change: ChangeId, seen: CommitRange },
    /// I finished a review of the change, made on `head`, `at` that moment. It is kept before this is said, and it is said
    /// once.
    ChangeReviewed {
        change: ChangeId,
        /// Its number in the review log of the change, which has the review itself.
        review: ReviewId,
        head: CommitId,
        verdict: Verdict,
        at: Timestamp,
    },
    /// So many threads of the change wait for me now, `answered` by a session and not resolved. It says so once each time
    /// the number is another one, also for what was kept in a run before.
    ThreadsAnswered { change: ChangeId, answered: usize },
    /// Another verdict of mine on the change is the last one now, or none: one that is kept is known since the start, or it
    /// went with the change. It is no news to anybody but the inbox: [`ChangeReviewed`](Self::ChangeReviewed) is.
    LastVerdictChanged { change: ChangeId },
    /// I viewed the file at `path` as the change has it now.
    FileViewed { change: ChangeId, path: String },
    /// I took the viewed mark of the file at `path` away.
    FileMarkedUnviewed { change: ChangeId, path: String },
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
