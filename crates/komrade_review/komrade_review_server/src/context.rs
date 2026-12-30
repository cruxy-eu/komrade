//! The parts review is handed: the sources of rows of its inbox, its forges, its clones, and its stores.

use std::collections::BTreeMap;

use komrade_review::{
    Clones, ForgeHost, PullRequestContent, PullRequestFeed, PullRequestMerge, ReviewConfig,
    ReviewStores, SourceId,
};
use komrade_review_inbox::RowSource;

/// What review reaches outside its daemon through, as one context that a binary writes.
///
/// The binary picks each part: the sessions of its machine, the adapter of each forge, the clones on its disk
/// and the archive in its database for `komrade daemon`, and `komrade_review_memory` for `komrade-dev`
/// and the tests.
pub trait ReviewContext: Send + Sync + 'static {
    /// A source of rows of the inbox: the closed set of the ones that the binary's build knows, which may be one
    /// type. Review hears the branches of what it states, and the inbox its rows.
    type Rows: RowSource + 'static;

    /// A forge: the closed set of the forges that the binary's build knows, which may be one type.
    type Forge: PullRequestFeed + PullRequestContent + 'static;

    /// Merging on a forge: the closed set of the forges that can, which may be one type.
    type Merging: PullRequestMerge + 'static;

    /// Review's own clones, in which the commits and the diff of every change are read.
    type Clones: Clones + 'static;

    /// The stores of review: what it keeps from one run to the next.
    /// A daemon hands review its archive context here, of which review sees its own stores.
    type Stores: ReviewStores + 'static;

    /// The sources of rows, each by the name it has in the inbox. There may be none.
    fn row_sources(&self) -> &BTreeMap<SourceId, Titled<Self::Rows>>;

    /// The forges of the machine, by the host each serves. There may be none.
    fn forges(&self) -> &BTreeMap<ForgeHost, Titled<Self::Forge>>;

    /// Merging on the forge of `host`, or `None` when it cannot merge.
    fn merging(&self, host: &ForgeHost) -> Option<&Self::Merging>;

    /// Review's own clones.
    fn clones(&self) -> &Self::Clones;

    /// The stores of review.
    fn stores(&self) -> &Self::Stores;

    /// For how long review keeps the marks of a change that is gone: `review.keep_marks` of the user's
    /// configuration, and [`ReviewConfig::KEEP_MARKS_DAYS`] when nobody set it.
    fn keep_marks(&self) -> chrono::TimeDelta {
        chrono::TimeDelta::days(ReviewConfig::KEEP_MARKS_DAYS)
    }

    /// Of how many unread changes review has the pushed head fetched before anyone opens them: `review.fetch_ahead` of the
    /// user's configuration, and [`ReviewConfig::FETCH_AHEAD`] when nobody set it.
    fn fetch_ahead(&self) -> usize {
        ReviewConfig::FETCH_AHEAD
    }

    /// Of how many pull requests review keeps what their forge says in full: `review.keep_content` of the user's
    /// configuration, and [`ReviewConfig::KEPT_CONTENTS`] when nobody set it.
    fn keep_content(&self) -> usize {
        ReviewConfig::KEPT_CONTENTS
    }

    /// The most bytes of a diff that review keeps for a finished review: `review.largest_diff` of the user's
    /// configuration, and [`ReviewConfig::LARGEST_DIFF`] when nobody set it.
    fn largest_diff(&self) -> usize {
        ReviewConfig::LARGEST_DIFF
    }
}

/// A source with what the inbox calls it, as `Sessions` or `GitHub`.
pub struct Titled<S> {
    pub title: String,
    pub source: S,
}

impl<S> Titled<S> {
    pub fn new(title: &str, source: S) -> Self {
        Self {
            title: title.into(),
            source,
        }
    }
}
