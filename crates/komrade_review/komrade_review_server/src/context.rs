//! The parts review is handed: the sources of its inbox, and its clones.

use std::collections::BTreeMap;

use komrade_review::{Clones, ForgeHost, PullRequestFeed, RowSource, SourceId};

/// What review reaches outside its daemon through, as one context that a binary writes.
///
/// The binary picks each part: the sessions of its machine, the adapter of each forge and the clones on its disk
/// for `komrade daemon`, and `komrade_review_memory` for `komrade-dev` and the tests.
pub trait ReviewContext: Send + Sync + 'static {
    /// A source of rows: the closed set of the ones that the binary's build knows, which may be one type.
    type Rows: RowSource + 'static;

    /// A forge: the closed set of the forges that the binary's build knows, which may be one type.
    type Forge: PullRequestFeed + 'static;

    /// Review's own clones, in which the commits and the diff of every change are read.
    type Clones: Clones + 'static;

    /// The sources of rows, each by the name it has in the inbox. There may be none.
    fn row_sources(&self) -> &BTreeMap<SourceId, Titled<Self::Rows>>;

    /// The forges of the machine, by the host each serves. There may be none.
    fn forges(&self) -> &BTreeMap<ForgeHost, Titled<Self::Forge>>;

    /// Review's own clones.
    fn clones(&self) -> &Self::Clones;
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
