//! The contracts of review and of its inbox in memory, for tests and for `komrade-dev`.
//!
//! | Type | Fills | With |
//! |---|---|---|
//! | [`MemoryFeed`] | `PullRequestFeed` | The open pull requests of one forge that concern me, from a list, or nothing at all. |
//! | [`MemoryRows`] | `RowSource` | The rows it is told to state, each set in turn. |
//! | [`MemoryClones`] | `Clones` | The heads it is told to hold, each with its commits and its patch, and counts in their commits. It fetches nothing, and can be told that it does. |
//! | [`MemoryStores`] | `ReviewStores` | A store in memory for each kind of root that review keeps. |
//! | [`MemoryKnownPullRequestsStore`] | `KnownPullRequestsStore` | What each forge last said, for as long as the store lives. |
//! | [`MemoryKnownContentStore`] | `KnownContentStore` | What a forge last said of each pull request in full, for as long as the store lives. |
//! | [`MemoryChangeMarksStore`] | `ChangeMarksStore` | The marks of each change, for as long as the store lives. |
//! | [`MemoryReviewStore`] | `ReviewStore` | What I wrote about each change, for as long as the store lives. |
//! | [`MemoryDiffStore`] | `DiffStore` | The diffs that my reviews name, for as long as the store lives. |
//!
//! It hands over what it was given at once, when review asks for it, and again when a test changes it.
//! It touches nothing outside its process, and awaits its own channels alone.

mod clones;
mod feed;
mod queue;
mod rows;
mod stores;

pub use clones::{AnotherFetch, MemoryClones, MemoryHead};
pub use feed::MemoryFeed;
pub use rows::MemoryRows;
pub use stores::{
    MemoryChangeMarksStore, MemoryDiffStore, MemoryKnownContentStore, MemoryKnownPullRequestsStore,
    MemoryReviewStore, MemoryStores,
};
