//! The edge of review inside a daemon.
//!
//! One task owns review's state machine, `komrade_review::Review`, and the inbox,
//! `komrade_review_inbox::InboxProjection`: it hands review one input at a time, with the time,
//! and carries out what it returns.
//! It follows each source of rows and the feed of each forge. What a source of rows states is read twice:
//! review is handed its branches, and then the inbox its rows.
//! Each event of review goes to the inbox first, and then out, so the inbox misses none.
//! It binds the operations of `komrade_review_api` to inputs, maps the inbox to the wire's,
//! and publishes each change of it under the next revision.
//! It serves the stream of each change that someone follows: it tells review how many follow each,
//! gives a follower what the change is now, and publishes what became of it under the next revision of that change.
//! When review asks for a head, it asks the clones of the context on a task of its own, which fetches and reads
//! for as long as it takes, and hands review the answer as one more input.
//! When review asks what was merged from one branch, because someone is about to remove it, it asks the forge on a task
//! of its own too, and waits a short time for the answer.
//! It loads what the stores of the context kept of each forge before it takes anything else,
//! and saves each root that review says to keep, in the order in which review said so.
//!
//! | Type | Is |
//! |---|---|
//! | [`ReviewContext`] | The parts review is handed: the sources of rows and the forges, each as [`Titled`], its clones and its stores. |
//! | [`ReviewServer`] | The handle of the task: what the control server mounts, as the feature and as its changes. |
//! | [`ReviewInboxes`] | The inbox for each head that counts as unread, as subjects that the control server mounts. |
//! | [`ReviewEvents`] | What review tells without being asked, for the daemon to put on its bus. |
//!
//! It names no bus and no other feature: the daemon routes review's events.
//! Review never hears what the inbox shows.
//!
//! # IO
//!
//! This crate is part of the IO edge: it runs a task and its channels on Tokio, and reads the system clock.
//! The mapping to the wire is sans-IO code.

mod context;
mod drafts;
mod server;
mod wire;

pub use context::{ReviewContext, Titled};
pub use server::{Looks, ReviewEvents, ReviewInboxes, ReviewServer, Upkeep};
