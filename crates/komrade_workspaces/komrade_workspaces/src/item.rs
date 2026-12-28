//! The pull requests and the issues that a workspace may start from, as their forge has them.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use komrade_kernel::{BranchName, ItemNumber, Repository};

/// Which forges a number is looked up on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AskForge {
    /// Those that are switched on.
    #[default]
    IfOn,
    /// Also those that I switched off, because I said so for this one question. They stay off.
    Once,
}

/// What the forges have under a number.
pub trait ForgeItems: Send + Sync {
    /// What has `number` in each of `repositories`. Each forge is asked once at most, and one that is switched off
    /// only when `ask` says so.
    ///
    /// Somebody waits with a dialog open, so this answers within seconds, or with why it does not know.
    fn look_up(
        &self,
        number: ItemNumber,
        repositories: &BTreeSet<Repository>,
        ask: AskForge,
    ) -> impl Future<Output = BTreeMap<Repository, LookedUp>> + Send;
}

/// A pull request or an issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeItem {
    pub repository: Repository,
    pub number: ItemNumber,
    pub title: String,
    /// The login of whoever opened it.
    pub author: String,
    pub kind: ItemKind,
    /// When its forge said so last, when that gave no answer now. None for what it says now.
    pub as_of: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemKind {
    Issue {
        state: IssueState,
    },
    PullRequest {
        state: PullRequestState,
        /// The branch it comes from.
        branch: BranchName,
        /// The branch it merges into.
        base: BranchName,
        /// Whether its branch is in another repository.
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

/// What is known of a number in one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookedUp {
    Found(ForgeItem),
    /// No pull request and no issue there has it.
    Nothing,
    /// It is not known: `reason` says why.
    NotAnswered {
        reason: String,
    },
    /// It is not known, because I switched its forge off.
    SwitchedOff,
    /// Komrade knows no forge of the repository.
    NoForge,
}
