//! A pull request or an issue that somebody names by its number: review looks it up on its forge, and keeps nothing of it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use komrade_kernel::{ItemNumber, Repository};

use crate::contracts::FeedError;
use crate::pull_request::PullRequestSummary;
use crate::vocabulary::{BranchName, ForgeHost, Timestamp};

/// A pull request or an issue, as its forge has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeItem {
    pub repository: Repository,
    pub number: ItemNumber,
    pub title: String,
    /// The login of whoever opened it.
    pub author: String,
    pub kind: ItemKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemKind {
    Issue {
        state: IssueState,
    },
    PullRequest {
        state: PullRequestState,
        /// The branch it comes from.
        head: BranchName,
        /// The branch it merges into.
        base: BranchName,
        /// Whether its head branch is in another repository.
        from_fork: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueState {
    Open,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestState {
    Open,
    /// Open, and not ready for a review.
    Draft,
    Merged,
    Closed,
}

/// What a pull request or an issue says below its title, as it was written on its forge. Review keeps none.
///
/// It may hold what is nobody's business, so its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq)]
pub struct ItemText(String);

impl ItemText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Debug for ItemText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ItemText({} bytes)", self.0.len())
    }
}

/// Why there is no text of a pull request or an issue to read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ItemTextError {
    #[error("`{repository}` is on a host that review has no forge for")]
    NoForge { repository: Repository },
    /// Or I may not read it there.
    #[error("nothing that can be read in `{repository}` has the number {number}")]
    NoItem {
        repository: Repository,
        number: ItemNumber,
    },
    /// The forge gave no answer, or I switched it off.
    #[error("{error}")]
    NotAnswered { error: FeedError },
}

/// Which forges a number is looked up on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AskForge {
    /// Those that are switched on.
    #[default]
    IfOn,
    /// Also those that are switched off, for this one question. They stay off.
    Once,
}

/// What review knows of a number in one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookedUp {
    /// The forge has it now.
    Item(ForgeItem),
    /// The forge gave no answer, or was not asked, and had it `as_of` then.
    KnownItem { item: ForgeItem, as_of: Timestamp },
    /// No pull request and no issue there has the number.
    Nothing,
    /// The forge gave no answer, or was not asked, and nothing is known of the number.
    NotAnswered { error: FeedError },
    /// The repository is on a host that review has no forge for.
    NoForge,
}

/// Somebody who waits to hear what has a number, until each forge that was asked answered.
#[derive(Debug, Clone)]
pub(crate) struct LookUp {
    pub(crate) number: ItemNumber,
    pub(crate) waits_for: BTreeSet<ForgeHost>,
    pub(crate) found: BTreeMap<Repository, LookedUp>,
}

impl ForgeItem {
    /// The open pull request `summary`.
    pub(crate) fn of(number: ItemNumber, summary: &PullRequestSummary) -> Self {
        Self {
            repository: summary.repository.clone(),
            number,
            title: summary.title.clone(),
            author: summary.author.clone(),
            kind: ItemKind::PullRequest {
                state: match summary.draft {
                    true => PullRequestState::Draft,
                    false => PullRequestState::Open,
                },
                head: summary.head.clone(),
                base: summary.base.clone(),
                from_fork: summary.from_fork,
            },
        }
    }
}
