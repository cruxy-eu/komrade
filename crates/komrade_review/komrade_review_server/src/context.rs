//! The parts review is handed: the forges of its machine.

use std::collections::BTreeMap;

use komrade_review::{ForgeHost, PullRequestFeed};

/// What review reaches outside its daemon through, as one context that a binary writes.
///
/// The binary picks each part: the adapter of each forge for `komrade daemon`,
/// and `komrade_review_memory` for `komrade-dev` and the tests.
pub trait ReviewContext: Send + Sync + 'static {
    /// A forge: the closed set of the forges that the binary's build knows, which may be one type.
    type Forge: PullRequestFeed + 'static;

    /// The forges of the machine, by the host each serves. There may be none.
    fn forges(&self) -> &BTreeMap<ForgeHost, Self::Forge>;
}
