//! What the macOS menu bar item shows, without AppKit: what the daemon does and
//! how much agents ask me, and the words for both.
//!
//! It is apart from the binary so that every platform builds, lints and tests
//! it, and not the Mac alone.

pub mod daemon;
pub mod waiting;
