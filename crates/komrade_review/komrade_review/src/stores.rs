//! What review keeps from one run to the next, as contracts that a store fills and the edge runs.
//!
//! A store works on whole aggregate roots: it loads, saves and removes one, and nothing inside one.
//! It checks nothing: the root keeps its invariants, and a store hands back what it was handed.
//! Review runs none of these methods: `komrade_review_server` awaits them, hands review what was loaded as an
//! [`Input`](crate::Input), and saves what review returns as an [`Output`](crate::Output).

use exn::Exn;

use crate::change::ChangeId;
use crate::drafts::{KeptReviewLog, ListedReviewLogs};
use crate::forge::KnownPullRequests;
use crate::forge_content::{KeptContent, KnownContent};
use crate::kept_diff::KeptDiff;
use crate::marks::ChangeMarks;
use crate::pull_request::PullRequestId;
use crate::review_log::ReviewLog;
use crate::vocabulary::{DiffState, ForgeHost, Timestamp};

/// The stores that review needs, as one type: one store for each kind of root that review keeps.
///
/// Whatever keeps the archive of a daemon implements this once, and names the store of each kind.
/// Review reaches its stores through it, and names none.
pub trait ReviewStores: Send + Sync {
    /// What keeps what each forge last said.
    type KnownPullRequestsStore: KnownPullRequestsStore;

    /// What keeps what a forge last said of a pull request in full.
    type KnownContentStore: KnownContentStore;

    /// What keeps the marks of each change.
    type ChangeMarksStore: ChangeMarksStore;

    /// What keeps what I wrote about each change.
    type ReviewStore: ReviewStore;

    /// What keeps the diffs that my reviews name.
    type DiffStore: DiffStore;

    /// The store of what each forge last said.
    fn known_pull_requests(&self) -> &Self::KnownPullRequestsStore;

    /// The store of what a forge last said of each pull request in full.
    fn known_content(&self) -> &Self::KnownContentStore;

    /// The store of the marks of each change.
    fn change_marks(&self) -> &Self::ChangeMarksStore;

    /// The store of what I wrote about each change.
    fn review_logs(&self) -> &Self::ReviewStore;

    /// The store of the diffs that my reviews name.
    fn kept_diffs(&self) -> &Self::DiffStore;
}

/// What each forge last said, kept from one run to the next: a store of [`KnownPullRequests`], one root for
/// each forge, by its host.
///
/// What a source of checkouts states is not kept anywhere: a source states it again when it is followed.
pub trait KnownPullRequestsStore: Send + Sync {
    /// Every root that is kept, in no order. A store that was never handed one has none.
    fn load(
        &self,
    ) -> impl Future<Output = Result<Vec<KnownPullRequests>, Exn<KnownPullRequestsStoreError>>> + Send;

    /// Keeps `known` as the root of its forge, in place of the one that was kept of that forge.
    fn save(
        &self,
        known: &KnownPullRequests,
    ) -> impl Future<Output = Result<(), Exn<KnownPullRequestsStoreError>>> + Send;

    /// Removes the root of the forge of `host`. Removing one that is not kept changes nothing.
    fn remove(
        &self,
        host: &ForgeHost,
    ) -> impl Future<Output = Result<(), Exn<KnownPullRequestsStoreError>>> + Send;
}

/// Why what the forges last said was not loaded, saved or removed.
///
/// All three fail in one way for review, which goes on with what it holds in this run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KnownPullRequestsStoreError {
    /// What keeps the roots could not be read or written.
    #[error("what the forges last said could not be read or written where it is kept")]
    Failed,
}

/// What a forge last said of each pull request that I opened, in full, kept from one run to the next: a store of
/// [`KnownContent`], one root for each pull request.
///
/// The forge says all of it again, so a root that cannot be read is no loss: the next one takes its place.
pub trait KnownContentStore: Send + Sync {
    /// Which roots are kept, in no order. What names no root that can be read is removed: nobody could ask for it.
    fn list(&self)
    -> impl Future<Output = Result<Vec<KeptContent>, KnownContentStoreError>> + Send;

    /// The root of `pull_request`, or none when none is kept.
    fn load(
        &self,
        pull_request: &PullRequestId,
    ) -> impl Future<Output = Result<Option<KnownContent>, KnownContentStoreError>> + Send;

    /// Keeps `content` as the root of its pull request, in place of the one that was kept of that.
    fn save(
        &self,
        content: &KnownContent,
    ) -> impl Future<Output = Result<(), KnownContentStoreError>> + Send;

    /// Notes that the forge said the same of the pull request of `kept` at `now` as it did at the moment of `kept`.
    ///
    /// It changes nothing when no root of that moment is kept: what is kept then may say something else, and would pass for
    /// newer than it is.
    fn said_again(
        &self,
        kept: &KeptContent,
        now: Timestamp,
    ) -> impl Future<Output = Result<(), KnownContentStoreError>> + Send;

    /// Removes the root of `pull_request`. Removing one that is not kept changes nothing.
    fn remove(
        &self,
        pull_request: &PullRequestId,
    ) -> impl Future<Output = Result<(), KnownContentStoreError>> + Send;
}

/// Why what a forge said of a pull request was not loaded, saved or removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KnownContentStoreError {
    /// What keeps the roots could not be read or written.
    #[error(
        "what a forge said of a pull request could not be read or written where it is kept: {reason}"
    )]
    Failed { reason: String },
}

/// The marks of each change, kept from one run to the next: a store of [`ChangeMarks`], one root for each change
/// that has any.
pub trait ChangeMarksStore: Send + Sync {
    /// Every root that is kept, in no order, and which of them cannot be read. A store that was never handed one has none.
    fn load(
        &self,
    ) -> impl Future<Output = Result<LoadedChangeMarks, Exn<ChangeMarksStoreError>>> + Send;

    /// Keeps `marks` as the root of its change, in place of the one that was kept of that change.
    fn save(
        &self,
        marks: &ChangeMarks,
    ) -> impl Future<Output = Result<(), Exn<ChangeMarksStoreError>>> + Send;

    /// Removes the root of `change`. Removing one that is not kept changes nothing.
    fn remove(
        &self,
        change: &ChangeId,
    ) -> impl Future<Output = Result<(), Exn<ChangeMarksStoreError>>> + Send;
}

/// What a [`ChangeMarksStore`] keeps.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LoadedChangeMarks {
    pub marks: Vec<ChangeMarks>,
    /// The changes whose marks are there, and are none that this build reads.
    pub not_read: Vec<ChangeId>,
}

/// Why the marks of the changes were not loaded, saved or removed.
///
/// All three fail in one way for review, which goes on with what it holds in this run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChangeMarksStoreError {
    /// What keeps the roots could not be read or written.
    #[error("the marks of the changes could not be read or written where they are kept")]
    Failed,
}

/// What I wrote about each change, kept durably: a store of [`ReviewLog`], one root for each change I wrote about.
///
/// It cannot be read again from anywhere else, so a root is loaded when its change is looked at, and review writes none
/// over one that it could not load.
///
/// Since when a change is gone stands next to its root and not in it, so review notes it without loading what I wrote.
pub trait ReviewStore: Send + Sync {
    /// Which logs are kept, in no order, with what review has to know of each before anybody looks at its change.
    fn list(&self) -> impl Future<Output = Result<ListedReviewLogs, ReviewStoreError>> + Send;

    /// Keeps since when the change of `log` is gone, or that it is not. It changes nothing when no root is kept of it.
    fn note_gone(
        &self,
        log: &KeptReviewLog,
    ) -> impl Future<Output = Result<(), ReviewStoreError>> + Send;

    /// The root of `change`, or none when none is kept.
    fn load(
        &self,
        change: &ChangeId,
    ) -> impl Future<Output = Result<Option<ReviewLog>, ReviewStoreError>> + Send;

    /// Keeps `log` as the root of its change, in place of the one that was kept of that change. Since when the change is
    /// gone stays as it is.
    fn save(&self, log: &ReviewLog) -> impl Future<Output = Result<(), ReviewStoreError>> + Send;

    /// Keeps the root of `change` [emptied](ReviewLog::emptied) in its place, as one of a change that is not gone.
    /// It changes nothing when none is kept. One that cannot be read is removed: its numbers are lost with it.
    fn empty(&self, change: &ChangeId)
    -> impl Future<Output = Result<(), ReviewStoreError>> + Send;
}

/// Why what I wrote about a change was not loaded, saved or removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReviewStoreError {
    /// What keeps the roots could not be read or written.
    #[error("what I wrote about a change could not be read or written where it is kept: {reason}")]
    Failed { reason: String },
}

/// The diffs that my reviews name, kept durably: a store of [`KeptDiff`], one root for each, by its state.
///
/// A diff is large, and more than one review can name it, so it is a root of its own and no part of a [`ReviewLog`].
/// Which of them are still named only the logs say.
pub trait DiffStore: Send + Sync {
    /// Which roots are kept, in no order, without loading them.
    fn list(&self) -> impl Future<Output = Result<Vec<DiffState>, DiffStoreError>> + Send;

    /// The root that `state` names, or none when none is kept.
    fn load(
        &self,
        state: &DiffState,
    ) -> impl Future<Output = Result<Option<KeptDiff>, DiffStoreError>> + Send;

    /// Keeps `diff`. One that is kept already stays the one root of its state.
    fn save(&self, diff: &KeptDiff) -> impl Future<Output = Result<(), DiffStoreError>> + Send;

    /// Removes the root that `state` names. Removing one that is not kept changes nothing.
    fn remove(&self, state: &DiffState) -> impl Future<Output = Result<(), DiffStoreError>> + Send;
}

/// Why a diff that a review names was not listed, loaded, saved or removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiffStoreError {
    /// What keeps the roots could not be read or written.
    #[error("the diff of a review could not be read or written where it is kept: {reason}")]
    Failed { reason: String },
}
