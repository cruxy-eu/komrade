//! Merging the pull request of a change on its forge: the one thing that review asks a forge to do.
//!
//! I merge what I saw: its head, its base and the method. A merge that was sent is never sent again: when no answer came,
//! it may have happened.

use std::collections::BTreeMap;
use std::fmt;

use crate::change::ChangeId;
use crate::contracts::FeedError;
use crate::pull_request::PullRequestId;
use crate::request::Ticket;
use crate::vocabulary::{BranchName, CommitId, ForgeHost, Timestamp};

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
    /// No rule asks for them, so the forge would merge over one that failed after I looked. They may have passed since.
    pub checks: ChecksAtMerge,
    /// The same of a review. None may be against it any more.
    pub reviews: ReviewsAtMerge,
}

/// How a merge ended at its forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeEnded {
    pub came_to: Result<(), NotMerged>,
    /// Until when the forge asked to wait as it was asked what came of the merge. That says nothing of the merge itself.
    pub wait_until: Option<Timestamp>,
}

impl From<Result<(), NotMerged>> for MergeEnded {
    fn from(came_to: Result<(), NotMerged>) -> Self {
        Self {
            came_to,
            wait_until: None,
        }
    }
}

impl NotMerged {
    /// Whether it was sent to its forge and may be merged by now all the same, by it or by another merge.
    pub fn leaves_open_whether_it_is_merged(&self) -> bool {
        match self {
            Self::AnotherHead { .. } | Self::Refused { .. } | Self::NotKnown { .. } => true,
            Self::CannotMerge
            | Self::NoPullRequest
            | Self::MergedAlready { .. }
            | Self::AnotherBase { .. }
            | Self::Stopped { .. }
            | Self::OtherChecks { .. }
            | Self::OtherReviews { .. }
            | Self::NotAnswered { .. } => false,
        }
    }
}

impl MergeWhat {
    /// Whether it is still what I saw, by what the forge says of it now. A forge may let me merge past a rule, and it does
    /// not know what I saw, so whoever merges asks this right before.
    ///
    /// # Errors
    ///
    /// It is over, it is somewhere else, something stands in the way, or something came up against it that I did not see.
    pub fn may_be_merged(&self, forge: &Mergeable) -> Result<(), NotMerged> {
        match &forge.stands {
            // What is over says so, whatever it is at now.
            MergeStands::Merged => Err(NotMerged::MergedAlready {
                head: forge.head.clone(),
            }),
            MergeStands::Stopped {
                by: by @ StopsMerge::Closed,
            } => Err(NotMerged::Stopped { by: *by }),
            MergeStands::Stopped { by } => {
                self.is_there(forge)?;
                Err(NotMerged::Stopped { by: *by })
            }
            MergeStands::Ready { checks, reviews } => {
                self.is_there(forge)?;
                if checks.are_against_what_i_saw(&self.checks) {
                    let now = checks.clone();
                    return Err(NotMerged::OtherChecks { now });
                }
                if *reviews != self.reviews && *reviews != ReviewsAtMerge::NoneAgainst {
                    return Err(NotMerged::OtherReviews { now: *reviews });
                }
                Ok(())
            }
        }
    }

    /// Whether the pull request has the head and the base that I saw.
    fn is_there(&self, forge: &Mergeable) -> Result<(), NotMerged> {
        if forge.head != self.head {
            let now = Some(forge.head.clone());
            return Err(NotMerged::AnotherHead { now });
        }
        if forge.base != self.base {
            let now = forge.base.clone();
            return Err(NotMerged::AnotherBase { now });
        }
        Ok(())
    }

    /// What came of a merge that was sent and ended with `error`, by what the forge says of the pull request after it.
    ///
    /// # Errors
    ///
    /// It is not merged, or another merge did it. One that is still open proves nothing: the forge may be at it.
    pub fn came_to(&self, error: NotMerged, forge: &Mergeable) -> Result<(), NotMerged> {
        match forge.stands {
            MergeStands::Ready { .. } | MergeStands::Stopped { .. } => Err(error),
            MergeStands::Merged => match error {
                NotMerged::NotKnown { .. } if self.is_there(forge).is_ok() => Ok(()),
                _ => Err(NotMerged::MergedAlready {
                    head: forge.head.clone(),
                }),
            },
        }
    }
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
    /// One failed. Others may still run.
    Failed(FailedChecks),
    /// The forge says no more than that one still runs. Some may have failed all the same.
    Running(FailedChecks),
    /// The forge did not say it.
    NotSaid,
}

impl ChecksAtMerge {
    /// Whether something speaks against a merge in these that I did not see in `seen`. No rule asks for any of it, so
    /// the forge would merge.
    fn are_against_what_i_saw(&self, seen: &Self) -> bool {
        let nothing = FailedChecks::default();
        let seen_failed = match seen {
            Self::Failed(failed) | Self::Running(failed) => failed,
            Self::NoChecks | Self::Passed | Self::NotSaid => &nothing,
        };
        match self {
            Self::Passed => false,
            Self::Failed(failed) => failed.has_more_than(seen_failed),
            Self::Running(failed) => {
                !matches!(seen, Self::Running(_)) || failed.has_more_than(seen_failed)
            }
            Self::NoChecks | Self::NotSaid => self != seen,
        }
    }
}

/// The checks of a head that failed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FailedChecks {
    /// By the names that their forge gives them, in order. Two of one name are there twice.
    pub named: Vec<String>,
    /// How many failed besides, which the forge does not name.
    pub unnamed: u32,
}

impl FailedChecks {
    /// Whether one failed here that is not in `seen`.
    fn has_more_than(&self, seen: &Self) -> bool {
        let count = |failed: &Self, name: &String| {
            let named = failed.named.iter().filter(|it| *it == name);
            named.count()
        };
        let mut named = self.named.iter();
        self.unnamed > seen.unnamed || named.any(|name| count(self, name) > count(seen, name))
    }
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
    /// The head of the pull request is another one than the merge names. `now` is `None` when the forge said so as it
    /// refused.
    #[error("the pull request is at another commit by now")]
    AnotherHead { now: Option<CommitId> },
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
    /// The forge may have the request, and did not say what came of it.
    #[error("it is not known whether it was merged: {reason}")]
    NotKnown { reason: String },
}

/// Why review does not say whether the pull request of a change can be merged.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CanMergeError {
    #[error("review knows no change `{change}`")]
    UnknownChange { change: ChangeId },
    /// None that is open. Or the forge has it no more, or I may not read it.
    #[error("`{change}` has no open pull request")]
    NoPullRequest { change: ChangeId },
    #[error("its forge cannot merge")]
    ForgeCannotMerge,
    #[error("{error}")]
    NotAnswered { error: FeedError },
}

/// Why review did not merge, or does not know whether it did.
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
    asks: BTreeMap<Ticket, ChangeId>,
    merges: BTreeMap<Ticket, Merges>,
    /// The merges that a forge is still at, though I was told that it is not known whether they were merged.
    late: BTreeMap<Ticket, PullRequestId>,
    /// Until when a forge asked to wait, as it was asked here.
    waits: BTreeMap<ForgeHost, Timestamp>,
}

#[derive(Debug, Clone)]
pub(crate) struct Merges {
    pub(crate) change: ChangeId,
    pub(crate) pull_request: PullRequestId,
    pub(crate) what: MergeWhat,
}

/// A merge that ended.
pub(crate) enum Ended {
    /// Somebody waits for it.
    InTime(Merges),
    /// I was told that it is not known.
    Late(PullRequestId),
}

impl Merging {
    /// Whether `pull_request` is being merged, also when nobody waits for it any more.
    pub(crate) fn is_on_its_way(&self, pull_request: &PullRequestId) -> bool {
        let merging = self.merges.values().map(|it| &it.pull_request);
        merging
            .chain(self.late.values())
            .any(|it| it == pull_request)
    }

    pub(crate) fn asked(&mut self, id: Ticket, change: ChangeId) {
        self.asks.insert(id, change);
    }

    pub(crate) fn answered(&mut self, id: Ticket) -> Option<ChangeId> {
        self.asks.remove(&id)
    }

    pub(crate) fn sent(&mut self, id: Ticket, merges: Merges) {
        self.merges.insert(id, merges);
    }

    /// Whoever waits for the merge `id` waits no longer. The change that it is of, when somebody waits for such a merge.
    pub(crate) fn is_late(&mut self, id: Ticket) -> Option<ChangeId> {
        let merges = self.merges.remove(&id)?;
        self.late.insert(id, merges.pull_request);
        Some(merges.change)
    }

    pub(crate) fn ended(&mut self, id: Ticket) -> Option<Ended> {
        if let Some(merges) = self.merges.remove(&id) {
            return Some(Ended::InTime(merges));
        }
        self.late.remove(&id).map(Ended::Late)
    }

    /// The forge of `host` said `error`, which may be that it asks to wait.
    pub(crate) fn heard(&mut self, host: &ForgeHost, error: &FeedError) {
        if let FeedError::AskedToWait { until } = error {
            self.wait_until(host, *until);
        }
    }

    pub(crate) fn wait_until(&mut self, host: &ForgeHost, until: Timestamp) {
        let waits = self.waits.entry(host.clone()).or_insert(until);
        *waits = (*waits).max(until);
    }

    /// Until when the forge of `host` asked to wait, when that is after `now`.
    pub(crate) fn waits_until(&self, host: &ForgeHost, now: Timestamp) -> Option<Timestamp> {
        self.waits.get(host).copied().filter(|until| now < *until)
    }
}

/// What it means for `change` that its forge did not say whether it can be merged.
pub(crate) fn not_said(change: ChangeId, error: MergeableError) -> CanMergeError {
    match error {
        MergeableError::CannotMerge => CanMergeError::ForgeCannotMerge,
        MergeableError::NoPullRequest => CanMergeError::NoPullRequest { change },
        MergeableError::NotAnswered { error } => CanMergeError::NotAnswered { error },
    }
}

/// What it means for a merge that its forge is not asked at all.
pub(crate) fn not_asked(error: CanMergeError) -> MergeError {
    match error {
        CanMergeError::UnknownChange { change } => MergeError::UnknownChange { change },
        CanMergeError::NoPullRequest { change } => MergeError::NoPullRequest { change },
        CanMergeError::ForgeCannotMerge => MergeError::ForgeCannotMerge,
        CanMergeError::NotAnswered { error } => MergeError::NotAnswered { error },
    }
}

/// What it means for `change` that its forge did not merge `what`.
pub(crate) fn not_merged(change: ChangeId, what: MergeWhat, error: NotMerged) -> MergeError {
    let MergeWhat { head, base, .. } = what;
    match error {
        NotMerged::CannotMerge => MergeError::ForgeCannotMerge,
        NotMerged::NoPullRequest => MergeError::NoPullRequest { change },
        NotMerged::MergedAlready { head } => MergeError::MergedAlready { head },
        NotMerged::AnotherHead { now } => MergeError::AnotherHead { head, now },
        NotMerged::AnotherBase { now } => MergeError::AnotherBase { base, now },
        NotMerged::Stopped { by } => MergeError::Stopped { by },
        NotMerged::OtherChecks { now } => MergeError::OtherChecks { now },
        NotMerged::OtherReviews { now } => MergeError::OtherReviews { now },
        NotMerged::Refused { reason } => MergeError::Refused { reason },
        NotMerged::NotAnswered { error } => MergeError::NotAnswered { error },
        NotMerged::NotKnown { reason } => MergeError::NotKnown { reason },
    }
}
