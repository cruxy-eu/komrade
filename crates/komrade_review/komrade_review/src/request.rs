//! What a client asks of review, and what review answers.

use komrade_kernel::{ItemNumber, Repository};

use crate::change::ChangeId;
use crate::item::{ItemText, ItemTextError};
use crate::pull_request::CheckedBranch;
use crate::vocabulary::CommitId;

/// One request of a client, as the edge numbers it: the [`Answer`](crate::Output::Answer) that ends it names the same.
///
/// The edge hands out the numbers, and review keeps them only until it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(u64);

impl RequestId {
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
    /// Set the read mark of `change` to `head`: the head I had on the screen.
    MarkRead { change: ChangeId, head: CommitId },
    /// Remove the read mark of `change`.
    MarkUnread { change: ChangeId },
    /// Ask the forges now how the pull request of each of `branches` stands, also of one that review does not know.
    CheckPullRequests { branches: Vec<ChangeId> },
    /// Ask the forge of `repository` now for the text of the pull request or the issue that has `number` there.
    ReadItemText {
        repository: Repository,
        number: ItemNumber,
    },
}

/// What review answers a [`Request`] with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Refreshed(Result<(), RefreshError>),
    /// The read mark that `mark-read` replaced, which there may not have been.
    MarkedRead(Result<Option<CommitId>, MarkError>),
    /// The read mark that `mark-unread` removed, which there may not have been.
    MarkedUnread(Result<Option<CommitId>, MarkError>),
    /// Each branch that was asked about, in the order it was asked in.
    PullRequestsChecked(Vec<CheckedBranch>),
    ItemTextRead(Result<ItemText, ItemTextError>),
}

/// Why review set no mark.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarkError {
    /// Review holds no such change: no checkout has its branch, and no forge an open pull request of it.
    #[error("review knows no change `{change}`")]
    UnknownChange { change: ChangeId },
}

/// Why review did not refresh.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RefreshError {
    /// Review holds no change of the repository, so it knows no forge to ask for it.
    #[error("review knows no repository `{repository}`")]
    UnknownRepository { repository: Repository },
}
