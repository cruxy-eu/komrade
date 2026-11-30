//! The contracts of review in memory, for tests and for `komrade-dev`.
//!
//! | Type | Fills | With |
//! |---|---|---|
//! | [`MemoryLocalChanges`] | `LocalChanges` | The state of each checkout, from a list. A checkout that is not on it has no worktree. |
//! | [`MemoryFeed`] | `PullRequestFeed` | The open pull requests of each repository, from a list, or nothing at all. |
//!
//! Each hands over what it was given at once, when review asks for it, and again when a test changes it.
//! They touch nothing outside their process, and await their own channels alone.

mod feed;
mod local_changes;
mod queue;

pub use feed::MemoryFeed;
pub use local_changes::MemoryLocalChanges;
