//! What review tells without being asked, for whoever the composition root routes it to.

use crate::change::ChangeId;
use crate::vocabulary::{CommitId, PullRequestNumber};

/// Something that happened to a change of the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewEvent {
    /// A change came into the inbox.
    ChangeAppeared { change: ChangeId },
    /// A change of the inbox is at another commit.
    ChangeMoved {
        change: ChangeId,
        head_commit: CommitId,
    },
    /// What a forge says of the pull request of a change of the inbox changed, or another one is the change's now.
    PullRequestChanged {
        change: ChangeId,
        pull_request: PullRequestNumber,
    },
    /// A change left the inbox: its pull request was merged or closed, or concerns me no more.
    ChangeLeft { change: ChangeId },
}
