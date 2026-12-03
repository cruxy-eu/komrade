//! The inbox of komrade HQ: the rows of review as a list, the selection, the search and the filter.
//!
//! `docs/specs/domains/hq.md` describes the app, and this crate is one feature of it, whole: its state, and the
//! view that draws that state.
//! [`InboxState`] takes what I did in the inbox and what review said, and answers with what happened that the rest
//! of the app may care about: its [`InboxEvent`]s. It names no other feature, and the app routes its events.
//! What the window shows of it now is its [`InboxView`].
//!
//! | Type | Is |
//! |---|---|
//! | [`InboxState`] | The inbox of one window. |
//! | [`InboxInput`], [`InboxCommand`] | What reaches it: a message of review, and what I did. |
//! | [`InboxEvent`], [`SelectedRow`] | What happened in it: the selection came to another row, the keys went into the search field or left it. |
//! | [`InboxView`] | What the window shows: the inbox as groups of rows, the strip of the selected row, where the selection is. |
//! | [`KEYMAP`] | Which key runs which command of the inbox, and where. |
//! | [`words`] | What the view says in words. |
//! | [`fixtures`] | An inbox to show without a daemon, as values of review's wire types. |
//! | `ui` | The view, drawn with gpui, behind the feature `ui`. |
//!
//! The inbox is review's, as `komrade_review_api` holds it: the state keeps what the stream brought, and decides
//! nothing about a row beyond how it is listed.
//!
//! ```
//! use komrade_hq_inbox::{InboxCommand, InboxInput, InboxState, fixtures};
//!
//! let mut inbox = InboxState::new();
//! inbox.handle(InboxInput::Review(fixtures::snapshot()));
//! inbox.handle(InboxInput::Command(InboxCommand::NextRow));
//!
//! let view = inbox.view();
//! let mut rows = view.groups.iter().flat_map(|group| &group.rows);
//! let selected = rows.find(|row| row.selected).expect("a row is selected");
//! assert_eq!(selected.title, "operations");
//! assert_eq!(selected.number, Some(104));
//! ```
//!
//! # IO
//!
//! Without the feature `ui` this crate is sans-IO. The feature adds the module `ui`, which draws with gpui.

mod arrange;
pub mod fixtures;
mod keymap;
mod state;
mod view;
pub mod words;

#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;

pub use arrange::Filter;
pub use keymap::KEYMAP;
pub use state::{InboxCommand, InboxEvent, InboxInput, InboxMessage, InboxState, SelectedRow};
pub use view::{
    BranchView, ChecksMark, ChecksView, Empty, GroupView, Guide, InboxView, RowIcon, RowView,
    SearchView, StackView, Strip,
};
