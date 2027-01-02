//! The look that every view of komrade HQ shares.
//!
//! A feature of the app draws its own view, in the look of `docs/specs/hq-main-screen.html`, and inside Changes in that
//! of `docs/specs/pr-review-v2.html`, from which the values of the tokens are. This crate holds that look, so that no
//! feature names another to share it.
//!
//! | Module | Holds |
//! |---|---|
//! | [`theme`] | Every colour of the mockup as a named token, and its fonts. |
//! | [`icons`] | The icons of the mockup, and the source the app loads them from. |
//! | [`fade`] | The shade at the side of a box that its lines go on to. |
//! | [`toast`] | The small cards over the window that say something for a while. |
//! | [`search_field`] | The field in which I type words to find something by. |
//! | [`drop_down`] | A list of choices that drops from what I pressed. |
//! | [`bits`] | The small elements that several views share. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it names gpui, and builds on macOS alone.

#![cfg(target_os = "macos")]

pub mod bits;
pub mod drop_down;
pub mod fade;
pub mod icons;
pub mod search_field;
pub mod theme;
pub mod toast;

pub use icons::Icon;
pub use theme::Theme;
