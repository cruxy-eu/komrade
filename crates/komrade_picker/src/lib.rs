//! The session picker, as state: the sessions and the worktrees of this machine, grouped by their project, of the
//! fleet or of the user's config, the tmux sessions that are none of komrade's, what was opened last, a search, marks,
//! a dialog that starts a session, and what each key asks for.
//!
//! It is sans-IO: [`Picker::handle`] takes a key, what the daemon says on its live streams or an answer of it, and
//! returns what to do. Whoever runs it follows the streams, sends the requests, and draws it.
//!
//! | Type | Is |
//! |---|---|
//! | [`Picker`], [`PickerConfiguration`] | The state, and what it is opened with. |
//! | [`Input`], [`Effect`] | What goes in, and what it asks for. |
//! | [`Request`], [`Answer`] | An operation of the control plane, and what came of it. |
//! | [`Choice`] | What I picked, which closes the picker. |
//!
//! With the feature `ui`, the module `ui` draws it with ratatui and reads the keys of a terminal.

// What only the view reads is there without it, too.
#![cfg_attr(not(feature = "ui"), allow(dead_code))]

mod app;
mod key;
mod live;
mod picker;
mod recent;
mod removal;
mod rows;
mod search;
#[cfg(feature = "ui")]
pub mod ui;

pub use app::Choice;
pub use key::Key;
pub use live::Followed;
pub use picker::{Answer, Effect, Input, Picker, PickerConfiguration, Request, RunsIn, Ticket};
pub use recent::PickerRecent;
