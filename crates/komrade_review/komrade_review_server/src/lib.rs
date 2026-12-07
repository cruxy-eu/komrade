//! The edge of review inside a daemon.
//!
//! One task owns review's state machine, `komrade_review::Review`: it hands it one input at a time,
//! with the time, and carries out what it returns.
//! It follows each source of rows and the feed of each forge, binds the operations of `komrade_review_api` to inputs,
//! maps review's inbox to the wire's, and publishes each change under the next revision.
//! It serves the stream of each change that someone follows: it tells review how many follow each,
//! gives a follower what the change is now, and publishes what became of it under the next revision of that change.
//! When review asks for a head, it asks the clones of the context on a task of its own, which fetches and reads
//! for as long as it takes, and hands review the answer as one more input.
//! It loads what the stores of the context kept of each forge before it takes anything else,
//! and saves each root that review says to keep, in the order in which review said so.
//!
//! | Type | Is |
//! |---|---|
//! | [`ReviewContext`] | The parts review is handed: the sources of rows and the forges, each as [`Titled`], its clones and its stores. |
//! | [`ReviewServer`] | The handle of the task: what the control server mounts, as the feature and as its changes. |
//! | [`ReviewEvents`] | What review tells without being asked, for the daemon to put on its bus. |
//!
//! It names no bus and no other feature: the daemon routes review's events.
//!
//! # IO
//!
//! This crate is part of the IO edge: it runs a task and its channels on Tokio, and reads the system clock.
//! The mapping to the wire is sans-IO code.

mod context;
mod server;
mod wire;

pub use context::{ReviewContext, Titled};
pub use server::{ReviewEvents, ReviewServer};
