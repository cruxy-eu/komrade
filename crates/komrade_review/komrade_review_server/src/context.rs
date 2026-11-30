//! The parts review is handed: git's side, and the forges of its machine.

use std::collections::BTreeMap;

use komrade_review::{LocalChanges, PullRequestFeed};

/// What review reaches outside its daemon through, as one context that a binary writes.
///
/// The binary picks each part: `komrade_review_git` and the adapter of each forge for `komrade daemon`,
/// and `komrade_review_memory` for `komrade-dev` and the tests.
pub trait ReviewContext: Send + Sync + 'static {
    /// Git's side of review.
    type LocalChanges: LocalChanges + 'static;
    /// A forge: the closed set of the forges that the binary's build knows, which may be one type.
    type Forge: PullRequestFeed + 'static;

    fn local_changes(&self) -> &Self::LocalChanges;

    /// The forges of the machine, by the host each serves, in lowercase: `github.com`. There may be none.
    fn forges(&self) -> &BTreeMap<String, Self::Forge>;
}
