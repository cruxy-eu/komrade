//! The look that every view of komrade HQ shares.
//!
//! A feature of the app draws its own view, and every view is in the look of the mockup
//! `docs/specs/pr-review-v2.html`. This crate holds that look, so that no feature names another to share it.
//!
//! | Module | Holds |
//! |---|---|
//! | [`theme`] | Every colour of the mockup as a named token, and its fonts. |
//! | [`icons`] | The icons of the mockup, and the source the app loads them from. |
//! | [`search_menu`] | A menu that I search by typing, over the window. |
//! | [`toast`] | The small cards over the window that say something for a while. |
//! | [`bits`] | The small elements that several views share. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it names gpui, and builds on macOS alone.

#![cfg(target_os = "macos")]

pub mod bits;
pub mod icons;
pub mod search_menu;
pub mod theme;
pub mod toast;

pub use icons::Icon;
pub use theme::Theme;
