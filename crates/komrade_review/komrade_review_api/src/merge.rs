//! The operations that merge the pull request of a change on its forge, for me alone.

use std::fmt;

use komrade_control_api::Operation;
use komrade_kernel::Repository;
use serde::{Deserialize, Serialize};

use crate::Review;

/// `merge`: merge the open pull request of a change on its forge, as it was on the screen: its head, its base, and
/// the method, the checks and the reviews that [`CanMerge`] said.
///
/// `{ "operation": "merge", "repository": "github.com/acme/widgets", "branch": "feature/one",
/// "head": "9f86d081…", "base": "main", "method": "squash",
/// "checks": { "is": "passed" }, "reviews": "none-against" }`
///
/// It answers once the forge merged it. That it is merged comes from the forge like every other merge. No session may ask
/// for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Merge {
    pub repository: Repository,
    pub branch: String,
    pub head: String,
    pub base: String,
    pub method: MergeMethod,
    pub checks: ChecksAtMerge,
    pub reviews: ReviewsAtMerge,
}

impl Operation for Merge {
    type Feature = Review;
    const NAME: &'static str = "merge";
    type Answer = ();
    type Error = MergeError;
}

/// `can-merge`: ask the forge now whether the open pull request of a change can be merged, and how. It merges nothing.
///
/// `{ "operation": "can-merge", "repository": "github.com/acme/widgets", "branch": "feature/one" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanMerge {
    pub repository: Repository,
    pub branch: String,
}

impl Operation for CanMerge {
    type Feature = Review;
    const NAME: &'static str = "can-merge";
    type Answer = Mergeable;
    type Error = CanMergeError;
}

/// What the forge says of a pull request that may be merged.
///
/// `{ "head": "9f86d081…", "base": "main", "method": "squash", "stands": { "is": "stopped", "by": "conflicts" } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mergeable {
    /// The commit the forge has for its head, or had when it was merged.
    pub head: String,
    /// The branch it merges into.
    pub base: String,
    pub method: MergeMethod,
    pub stands: MergeStands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MergeMethod {
    /// A commit with both sides as its parents.
    Merge,
    /// One commit for all of its commits.
    Squash,
    /// Each of its commits anew on the base.
    Rebase,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum MergeStands {
    /// It can be merged. No rule asks for the checks that did not pass, or for a review.
    Ready {
        checks: ChecksAtMerge,
        reviews: ReviewsAtMerge,
    },
    Merged,
    Stopped {
        by: StopsMerge,
    },
}

/// How the checks of a head stand that can be merged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum ChecksAtMerge {
    /// It has none.
    NoChecks,
    Passed,
    /// One failed. Others may still run.
    Failed(FailedChecks),
    /// The forge says no more than that one still runs. Some may have failed all the same.
    Running(FailedChecks),
    /// The forge did not say it, or in a word that this komrade does not know.
    #[serde(other)]
    NotSaid,
}

/// The checks of a head that failed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedChecks {
    /// By the names that their forge gives them, in order. Two of one name are there twice.
    pub named: Vec<String>,
    /// How many failed besides, which the forge does not name.
    pub unnamed: u32,
}

/// How the reviews on its forge stand of a pull request that can be merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewsAtMerge {
    /// None asks for changes. There may be none.
    NoneAgainst,
    ChangesRequested,
    /// The forge did not say it, or in a word that this komrade does not know.
    #[serde(other)]
    NotSaid,
}

/// What stands in the way of a merge first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StopsMerge {
    /// It was closed, and not merged.
    Closed,
    NoRight,
    Draft,
    Conflicts,
    Behind,
    /// Its base takes what is merged from a queue of the forge alone.
    Queue,
    ChangesRequested,
    ReviewMissing,
    ChecksFailed,
    ChecksRunning,
    Rule,
    NotKnownYet,
    #[serde(other)]
    Unknown,
}

impl fmt::Display for StopsMerge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Closed => "the pull request is closed",
            Self::NoRight => "you may not merge there",
            Self::Draft => "the pull request is a draft",
            Self::Conflicts => "it has conflicts with its base",
            Self::Behind => "it lacks commits of its base that a rule wants in it",
            Self::Queue => "its base is merged into by a queue, which komrade does not use",
            Self::ChangesRequested => "a review asks for changes",
            Self::ReviewMissing => "a review is missing",
            Self::ChecksFailed => "a check failed that has to pass",
            Self::ChecksRunning => "a check still runs that has to pass",
            Self::Rule => "a rule of the repository stops it",
            Self::NotKnownYet => "the forge still works out whether it can be merged",
            Self::Unknown => "something stops it that this komrade does not know",
        })
    }
}

/// Why it is not said whether a pull request can be merged.
///
/// With `serde`: `{ "error": "forge-cannot-merge" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum CanMergeError {
    #[error("review knows no change `{branch}` of `{repository}`")]
    UnknownChange {
        repository: Repository,
        branch: String,
    },
    /// None that is open. Or the forge has it no more, or I may not read it.
    #[error("`{branch}` of `{repository}` has no open pull request")]
    NoPullRequest {
        repository: Repository,
        branch: String,
    },
    #[error("its forge cannot merge")]
    ForgeCannotMerge,
    #[error("its forge is switched off")]
    SwitchedOff,
    /// It may be that the forge asks to wait, and until when.
    #[error("{reason}")]
    NotAnswered { reason: String },
    /// A session asked. Only I merge.
    #[error("only you can merge")]
    NotYours,
}

/// Why nothing was merged, or that it is not known whether it was.
///
/// With `serde`: `{ "error": "stopped", "by": "conflicts" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum MergeError {
    #[error("review knows no change `{branch}` of `{repository}`")]
    UnknownChange {
        repository: Repository,
        branch: String,
    },
    /// None that is open. Or the forge has it no more, or I may not read it.
    #[error("`{branch}` of `{repository}` has no open pull request")]
    NoPullRequest {
        repository: Repository,
        branch: String,
    },
    #[error("its forge cannot merge")]
    ForgeCannotMerge,
    /// It was pushed since it was on the screen, or `head` is no commit. `now` is there when it is known.
    #[error("the pull request is not at `{head}` any more")]
    AnotherHead {
        head: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now: Option<String>,
    },
    /// It was moved to another base since, or `base` is no branch. `now` is there when it is known.
    #[error("the pull request does not merge into `{base}` any more")]
    AnotherBase {
        base: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        now: Option<String>,
    },
    /// Its head was at this commit then.
    #[error("it was merged already")]
    MergedAlready { head: String },
    #[error("{by}")]
    Stopped { by: StopsMerge },
    /// They came to something since that was not on the screen, and that no rule stops it for. It may be asked for again
    /// with what they are now.
    #[error("the checks of the pull request are not as you saw them")]
    OtherChecks { now: ChecksAtMerge },
    /// As [`Self::OtherChecks`].
    #[error("the reviews of the pull request are not as you saw them")]
    OtherReviews { now: ReviewsAtMerge },
    /// I asked for it before, and the forge is not done with that.
    #[error("it is being merged already")]
    OnItsWay,
    /// This merge did nothing. One that was sent before may go through all the same. The reason is the forge's own.
    #[error("its forge refused: {reason}")]
    Refused { reason: String },
    #[error("its forge is switched off")]
    SwitchedOff,
    /// Nothing was sent. It may be that the forge asks to wait, and until when.
    #[error("{reason}")]
    NotAnswered { reason: String },
    /// It may be merged, or be merged yet. What the forge says of the pull request next tells it.
    #[error("it is not known whether it was merged: {reason}")]
    NotKnown { reason: String },
    /// The method is one that this daemon does not know.
    #[error("this komrade does not know that way to merge")]
    UnknownMethod,
    /// A session asked. Only I merge.
    #[error("only you can merge")]
    NotYours,
}
