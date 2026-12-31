//! What a client asks of review, and what review answers.

use komrade_kernel::{ItemNumber, Repository};

use crate::change::ChangeId;
use crate::commits::CommitRange;
use crate::contracts::ReadError;
use crate::item::{ItemText, ItemTextError};
use crate::marks::ViewState;
use crate::merging::{CanMergeError, MergeError, MergeWhat, Mergeable};
use crate::pull_request::CheckedBranch;
use crate::vocabulary::CommitId;

/// One request of a client, as the edge numbers it: the [`Answer`](crate::Output::Answer) that ends it names the same.
///
/// The edge hands out the numbers, and review keeps them only until it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ticket(u64);

impl Ticket {
    pub const fn new(number: u64) -> Self {
        Self(number)
    }

    pub const fn number(self) -> u64 {
        self.0
    }
}

/// What a client asks of review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Ask the forge of `repository` now, or every forge.
    Refresh { repository: Option<Repository> },
    /// Set the read mark of `change` to `head`, the head I had on the screen, when it `moves` there.
    MarkRead {
        change: ChangeId,
        head: CommitId,
        moves: MarkMoves,
    },
    /// Remove the read mark of `change`, or only when it is at `from`.
    MarkUnread {
        change: ChangeId,
        from: Option<CommitId>,
    },
    /// Set the seen mark of `change` to `seen`: the head I had on the screen, and the commit it was compared with there.
    MarkSeen { change: ChangeId, seen: CommitRange },
    /// Remove the seen mark of `change`.
    UnmarkSeen { change: ChangeId },
    /// Mark the file at `path` of `change` as viewed, as it is `at` the head I had on the screen, compared with the commit
    /// it was compared with there.
    MarkViewed {
        change: ChangeId,
        at: CommitRange,
        path: String,
    },
    /// Remove the viewed mark of the file at `path` of `change`.
    UnmarkViewed { change: ChangeId, path: String },
    /// Ask the forges now how the pull request of each of `branches` stands, also of one that review does not know.
    CheckPullRequests { branches: Vec<ChangeId> },
    /// Ask the forge of `repository` now for the text of the pull request or the issue that has `number` there.
    ReadItemText {
        repository: Repository,
        number: ItemNumber,
    },
    /// Ask the forge of `change` now whether its open pull request can be merged, and how.
    CanMerge { change: ChangeId },
    /// Have the forge of `change` merge its open pull request, as it was on the screen.
    Merge { change: ChangeId, what: MergeWhat },
}

/// Where a read mark that is there may go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkMoves {
    /// To a head that holds commits past it, and to the one that the change has now when neither is later, as after a
    /// rebase. At any other one it stays where it is.
    Forward,
    /// To any head, but only while it is at this one. Without any mark none is set.
    From(CommitId),
}

/// What came of [`Request::MarkRead`]. The mark stayed when both are the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkedRead {
    /// The read mark before, which there may not have been.
    pub was: Option<CommitId>,
    /// Where it is now, which is not the head that was asked for when it stayed.
    pub is: Option<CommitId>,
}

/// What review answers a [`Request`] with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Refreshed(Result<(), RefreshError>),
    MarkedRead(Result<MarkedRead, MarkError>),
    /// The read mark that `mark-unread` removed, which there may not have been.
    MarkedUnread(Result<Option<CommitId>, MarkError>),
    /// The seen mark that `mark-seen` replaced, which there may not have been.
    MarkedSeen(Result<Option<CommitRange>, MarkSeenError>),
    /// The seen mark that `unmark-seen` removed, which there may not have been.
    UnmarkedSeen(Result<Option<CommitRange>, MarkError>),
    /// Whether the file was viewed before `mark-viewed`.
    MarkedViewed(Result<ViewState, MarkViewedError>),
    /// Whether the file was viewed before `unmark-viewed`.
    UnmarkedViewed(Result<ViewState, MarkViewedError>),
    /// Each branch that was asked about, in the order it was asked in.
    PullRequestsChecked(Vec<CheckedBranch>),
    ItemTextRead(Result<ItemText, ItemTextError>),
    CanMerge(Result<Mergeable, CanMergeError>),
    Merged(Result<(), MergeError>),
}

/// Why review set no mark.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarkError {
    /// Review holds no such change: no checkout has its branch, and no forge an open pull request of it.
    #[error("review knows no change `{change}`")]
    UnknownChange { change: ChangeId },
}

/// Why review set no seen mark.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarkSeenError {
    /// As [`MarkError::UnknownChange`].
    #[error("review knows no change `{change}`")]
    UnknownChange { change: ChangeId },
    /// What the change was at that head could not be read in review's clone, so nothing could be compared with it later.
    #[error("what the change was at `{head}` was not read: {error}")]
    NotRead { head: CommitId, error: ReadError },
}

/// Why review set or removed no viewed mark.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarkViewedError {
    /// As [`MarkError::UnknownChange`].
    #[error("review knows no change `{change}`")]
    UnknownChange { change: ChangeId },
    /// Nobody looks at the change, or its commits are not there.
    #[error("review does not hold the files of `{change}` now")]
    NoFiles { change: ChangeId },
    /// It was pushed since it was on the screen.
    #[error("the change is at `{now}` now, and not at `{head}` any more")]
    AnotherHead { head: CommitId, now: CommitId },
    /// The same head is another change by now: it is compared with something else.
    #[error("the change is compared with `{now}` now, and not with `{base}` any more")]
    AnotherBase { base: CommitId, now: CommitId },
    #[error("the change has no file `{path}`")]
    NoSuchFile { path: String },
}

/// Why review did not refresh.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RefreshError {
    /// Review holds no change of the repository, so it knows no forge to ask for it.
    #[error("review knows no repository `{repository}`")]
    UnknownRepository { repository: Repository },
}
