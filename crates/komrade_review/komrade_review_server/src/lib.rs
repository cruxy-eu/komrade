//! The edge of review inside a daemon.
//!
//! One task owns review's state machine, `komrade_review::Review`: it hands it one input at a time,
//! with the time, and carries out what it returns.
//! It follows git's side and the feed of each forge, binds the operations of `komrade_review_api` to inputs,
//! maps review's inbox to the wire's, and publishes each change under the next revision.
//!
//! | Type | Is |
//! |---|---|
//! | [`ReviewContext`] | The parts review is handed: git's side, and the forges of its machine. |
//! | [`ReviewServer`] | The handle of the task: what the control server mounts, and what the daemon hands inputs. |
//! | [`ReviewEvents`] | What review tells without being asked, for the daemon to put on its bus. |
//!
//! It names no bus and no other feature: the daemon routes review's events, and hands it the fleet's checkouts.
//!
//! # IO
//!
//! This crate is part of the IO edge: it runs a task and its channels on Tokio, and reads the system clock.
//! The mapping to the wire is sans-IO code.

mod context;
mod server;
mod wire;

pub use context::ReviewContext;
pub use server::{ReviewEvents, ReviewServer};
