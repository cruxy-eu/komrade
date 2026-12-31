//! How work is broken into tasks, handed to workers, followed and closed.
//!
//! | Type | Is |
//! |---|---|
//! | [`Objective`], [`Brief`] | What is wanted, in one line, and what a worker is to do. |
//!
//! No `Debug` and no error says an objective or a brief.

mod text;

pub use text::{Brief, BriefError, Objective, ObjectiveError};
