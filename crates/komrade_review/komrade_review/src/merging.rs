//! Merging the pull request of a change on its forge: the one thing that review asks a forge to do.
//!
//! I merge what I saw: its head, its base and the method. A merge that was sent is never sent again: when no answer came,
//! it may have happened.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::change::ChangeId;
use crate::contracts::FeedError;
use crate::pull_request::PullRequestId;
use crate::request::Ticket;
use crate::vocabulary::{BranchName, CommitId, ForgeHost};

/// What a forge says of a pull request that I may want to merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mergeable {
    /// The commit the forge has for its head, or had when it was merged.
    pub head: CommitId,
    /// The branch it merges into.
    pub base: BranchName,
    /// The one that the forge offers me for the repository.
    pub method: MergeMethod,
    pub stands: MergeStands,
}

/// What I saw of a pull request that is merged, all of which has to be so still.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeWhat {
    pub head: CommitId,
    pub base: BranchName,
    pub method: MergeMethod,
    /// No rule asks for them, so the forge would merge over one that failed after I looked. They may have passed since, but none may have
    /// failed that I did not see.
    pub checks: ChecksAtMerge,
    /// The same of a review. None may be against it any more.
    pub reviews: ReviewsAtMerge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeMethod {
    /// A commit with both sides as its parents.
    Merge,
    /// One commit for all of its commits.
    Squash,
    /// Each of its commits anew on the base.
    Rebase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecksAtMerge {
    /// It has none.
    NoChecks,
    Passed,
    /// The names of those that failed, as the forge says them.
    Failed {
        checks: BTreeSet<String>,
    },
    Running,
    /// The forge did not say it.
    NotSaid,
}

/// How the reviews on its forge stand of a pull request that can be merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewsAtMerge {
    /// None asks for changes. There may be none.
    NoneAgainst,
    ChangesRequested,
    /// The forge did not say it.
    NotSaid,
}

/// What stands in the way of a merge first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        })
    }
}

/// Why a forge did not say whether a pull request can be merged.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MergeableError {
    /// No adapter says this: whoever asks does, when the forge has none that merges.
    #[error("the forge cannot merge")]
    CannotMerge,
    /// Or I may not read it there.
    #[error("the forge has no such pull request that can be read")]
    NoPullRequest,
    #[error("{error}")]
    NotAnswered { error: FeedError },
}

/// Why a forge did not merge, or why that is not known.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotMerged {
    /// No adapter says this: whoever asks does, when the forge has none that merges.
    #[error("the forge cannot merge")]
    CannotMerge,
    /// Or I may not read it there.
    #[error("the forge has no such pull request that can be read")]
    NoPullRequest,
    /// It was merged before, with its head at this commit.
    #[error("the pull request was merged already")]
    MergedAlready { head: CommitId },
    /// The head of the pull request is another one than the merge names.
    #[error("the pull request is at another commit by now")]
    AnotherHead,
    #[error("the pull request merges into `{now}` now")]
    AnotherBase { now: BranchName },
    #[error("{by}")]
    Stopped { by: StopsMerge },
    #[error("the checks of the pull request are not as they were seen")]
    OtherChecks { now: ChecksAtMerge },
    #[error("the reviews of the pull request are not as they were seen")]
    OtherReviews { now: ReviewsAtMerge },
    /// This merge did nothing. One that was sent before may go through all the same. The reason is the forge's own.
    #[error("the forge refused: {reason}")]
    Refused { reason: String },
    /// The forge did not take the request, so nothing was merged.
    #[error("{error}")]
    NotAnswered { error: FeedError },
    /// The forge has the request, and did not say what came of it.
    #[error("it is not known whether it was merged: {reason}")]
    NotKnown { reason: String },
}

/// Why review did not merge, does not say whether it can, or does not know whether it did.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MergeError {
    #[error("review knows no change `{change}`")]
    UnknownChange { change: ChangeId },
    /// None that is open. Or the forge has it no more, or I may not read it.
    #[error("`{change}` has no open pull request")]
    NoPullRequest { change: ChangeId },
    #[error("its forge cannot merge")]
    ForgeCannotMerge,
    /// It was pushed since it was on the screen. `now` is `None` when the forge said so as it refused.
    #[error("the pull request is not at `{head}` any more")]
    AnotherHead {
        head: CommitId,
        now: Option<CommitId>,
    },
    /// It was moved to another base since.
    #[error("the pull request does not merge into `{base}` any more")]
    AnotherBase { base: BranchName, now: BranchName },
    /// Its head was at this commit then.
    #[error("it was merged already")]
    MergedAlready { head: CommitId },
    #[error("{by}")]
    Stopped { by: StopsMerge },
    /// They came to something since that I did not see, and that no rule stops it for. I may merge it having seen it.
    #[error("the checks of the pull request are not as you saw them")]
    OtherChecks { now: ChecksAtMerge },
    /// As [`Self::OtherChecks`].
    #[error("the reviews of the pull request are not as you saw them")]
    OtherReviews { now: ReviewsAtMerge },
    /// I asked for it before, and the forge is not done with that.
    #[error("it is being merged already")]
    OnItsWay,
    /// This merge did nothing. One that was sent before may go through all the same.
    #[error("its forge refused: {reason}")]
    Refused { reason: String },
    /// Nothing was merged.
    #[error("{error}")]
    NotAnswered { error: FeedError },
    /// It may be merged. What the forge says of the pull request next tells it.
    #[error("it is not known whether it was merged: {reason}")]
    NotKnown { reason: String },
}

/// Who waits for a forge to say whether something can be merged, or to merge it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Merging {
    waits: BTreeMap<Ticket, Waits>,
    /// The merges that a forge is still at, though I was told that it is not known whether they were merged.
    late: BTreeMap<Ticket, Late>,
}

#[derive(Debug, Clone)]
pub(crate) struct Late {
    pub(crate) host: ForgeHost,
    pull_request: PullRequestId,
}

#[derive(Debug, Clone)]
pub(crate) struct Waits {
    pub(crate) change: ChangeId,
    pub(crate) host: ForgeHost,
    pub(crate) pull_request: PullRequestId,
    pub(crate) wants: WantsOfMerge,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WantsOfMerge {
    /// To know whether it can be merged.
    ToKnow,
    /// To have it merged as I saw it.
    Merge(MergeWhat),
}

impl Merging {
    /// Whether `pull_request` is being merged, also when nobody waits for it any more.
    pub(crate) fn is_on_its_way(&self, pull_request: &PullRequestId) -> bool {
        let merges = |it: &&Waits| matches!(it.wants, WantsOfMerge::Merge(_));
        let merging = self.waits.values().filter(merges);
        let late = self.late.values().map(|it| &it.pull_request);
        merging
            .map(|it| &it.pull_request)
            .chain(late)
            .any(|it| it == pull_request)
    }

    pub(crate) fn wait(&mut self, id: Ticket, waits: Waits) {
        self.waits.insert(id, waits);
    }

    /// Whoever waits for the merge `id` waits no longer. The host of its forge, when somebody waits for such a merge.
    pub(crate) fn is_late(&mut self, id: Ticket) -> Option<ForgeHost> {
        let waits = self.waits.get(&id)?;
        let WantsOfMerge::Merge(_) = waits.wants else {
            return None;
        };
        let Waits {
            host, pull_request, ..
        } = self.waits.remove(&id)?;
        let late = Late {
            host: host.clone(),
            pull_request,
        };
        self.late.insert(id, late);
        Some(host)
    }

    /// The late merge `id` ended.
    pub(crate) fn late_ended(&mut self, id: Ticket) -> Option<Late> {
        self.late.remove(&id)
    }

    pub(crate) fn answered(&mut self, id: Ticket) -> Option<Waits> {
        self.waits.remove(&id)
    }
}

/// What it means for `change` that its forge did not say whether it can be merged.
pub(crate) fn not_said(change: ChangeId, error: MergeableError) -> MergeError {
    match error {
        MergeableError::CannotMerge => MergeError::ForgeCannotMerge,
        MergeableError::NoPullRequest => MergeError::NoPullRequest { change },
        MergeableError::NotAnswered { error } => MergeError::NotAnswered { error },
    }
}

/// What it means for `change` that its forge did not merge `what`.
pub(crate) fn not_merged(change: ChangeId, what: MergeWhat, error: NotMerged) -> MergeError {
    let MergeWhat { head, base, .. } = what;
    match error {
        NotMerged::CannotMerge => MergeError::ForgeCannotMerge,
        NotMerged::NoPullRequest => MergeError::NoPullRequest { change },
        NotMerged::MergedAlready { head } => MergeError::MergedAlready { head },
        NotMerged::AnotherHead => MergeError::AnotherHead { head, now: None },
        NotMerged::AnotherBase { now } => MergeError::AnotherBase { base, now },
        NotMerged::Stopped { by } => MergeError::Stopped { by },
        NotMerged::OtherChecks { now } => MergeError::OtherChecks { now },
        NotMerged::OtherReviews { now } => MergeError::OtherReviews { now },
        NotMerged::Refused { reason } => MergeError::Refused { reason },
        NotMerged::NotAnswered { error } => MergeError::NotAnswered { error },
        NotMerged::NotKnown { reason } => MergeError::NotKnown { reason },
    }
}
