//! What review tells without being asked, for whoever the composition root routes it to.

use crate::change::ChangeId;
use crate::vocabulary::{CommitId, PullRequestNumber};

/// Something that happened to a change that a row of the inbox names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewEvent {
    /// A row names its branch now.
    ChangeAppeared { change: ChangeId },
    /// The pull request of a change of the inbox is at another commit.
    ChangeMoved {
        change: ChangeId,
        head_commit: CommitId,
    },
    /// What a forge says of the pull request of a change of the inbox changed: it came, it went, or it is another.
    PullRequestChanged {
        change: ChangeId,
        pull_request: Option<PullRequestNumber>,
    },
    /// No row names its branch any more.
    ChangeLeft { change: ChangeId },
}
