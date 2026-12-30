//! What a forge says of one pull request in full: the forge's part of the content of a change.
//!
//! All of it is what the forge says. It holds no commit and no patch of a clone.

use std::sync::Arc;

use crate::contracts::ContentError;
use crate::item::ItemText;
use crate::pull_request::PullRequestId;
use crate::vocabulary::{CommitId, Timestamp};

/// What a forge says of a pull request, as it had it at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeContent {
    /// The head that the forge had then, which the checks are of. The change may be at another one by now.
    pub head_commit: CommitId,
    pub description: ItemText,
    pub checks: ForgeChecks,
    pub timeline: Timeline,
}

/// The checks of the head of a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgeChecks {
    /// None when it has no check at all.
    Known {
        checks: Vec<ForgeCheck>,
        /// How many it has besides, which the forge did not name or that I may not read.
        left_out: u32,
    },
    /// The forge did not say them, which is not that there are none.
    NotSaid,
}

/// One check of a commit, as its last run stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeCheck {
    pub name: String,
    pub state: CheckState,
    /// Its page, when it has one.
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    /// It ended well, or was skipped.
    Passed,
    /// It ended any other way.
    Failed,
    /// It has not ended.
    Running,
}

/// What happened to a pull request, the oldest first.
///
/// The order is the forge's and not the one of the times: a commit can carry the time that it was made, and be pushed later.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Timeline {
    pub entries: Vec<TimelineEntry>,
    /// How many there are besides: older ones, and those that I may not read.
    pub left_out: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineEntry {
    /// Who did it, as the forge calls them. None when it does not say.
    pub by: Option<String>,
    pub at: Timestamp,
    pub what: Happened,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Happened {
    /// Commits were pushed.
    Push {
        /// The head after it, when the forge says it.
        head: Option<CommitId>,
        how: Pushed,
    },
    /// A commit that is in the pull request, from a forge that does not say when it was pushed. It was made then.
    Commit {
        commit: CommitId,
        title: ItemText,
    },
    Comment {
        text: ItemText,
        url: String,
    },
    /// A review that somebody wrote on the forge.
    Review {
        verdict: ForgeVerdict,
        text: ItemText,
        /// How many comments on lines it has.
        comments: u32,
        url: String,
    },
    Merge {
        /// The commit that merged it, when the forge says it.
        commit: Option<CommitId>,
    },
}

/// What a push did to the branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    /// It added commits to what was there.
    Added,
    /// It took the place of what was there.
    Replaced,
}

/// What a review on a forge says of a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForgeVerdict {
    Commented,
    Approved,
    RequestedChanges,
    /// It said something else before, and does not count any more.
    Dismissed,
}

/// What a forge last said of one pull request in full, with when it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownContent {
    pub pull_request: PullRequestId,
    /// When it was read.
    pub at: Timestamp,
    pub content: ForgeContent,
}

/// How the forge's part of the content of a pull request stands. What the forge last said stays until it says more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentNow {
    /// It is on its way.
    Reading {
        known: Option<Arc<KnownContent>>,
    },
    Read(Arc<KnownContent>),
    /// The forge did not say it when it was last to be read.
    NotRead {
        error: ContentError,
        known: Option<Arc<KnownContent>>,
    },
}
