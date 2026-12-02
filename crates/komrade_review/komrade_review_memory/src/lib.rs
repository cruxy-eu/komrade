//! The contracts of review in memory, for tests and for `komrade-dev`.
//!
//! | Type | Fills | With |
//! |---|---|---|
//! | [`MemoryFeed`] | `PullRequestFeed` | The open pull requests of one forge that concern me, from a list, or nothing at all. |
//!
//! It hands over what it was given at once, when review asks for it, and again when a test changes it.
//! It touches nothing outside its process, and awaits its own channels alone.

mod feed;
mod queue;

pub use feed::MemoryFeed;
