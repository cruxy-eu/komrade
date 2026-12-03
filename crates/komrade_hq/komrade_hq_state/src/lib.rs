//! komrade HQ as state: what its window shows, and what it asks of review.
//!
//! `docs/specs/domains/hq.md` describes the app, and this crate holds all of it that needs no window.
//! [`Hq`] takes what I did and what review said, and answers what the shell has to do.
//! What the window shows now is its [`View`]. The shell, `komrade_hq`, draws that and listens.
//!
//! | Type | Is |
//! |---|---|
//! | [`Hq`] | The state of one window. |
//! | [`Input`], [`Command`] | What reaches the state: a message of review, the state of its stream, and what I did. |
//! | [`Effect`] | What the shell does for the state: follow the stream of review, send an operation. |
//! | [`View`] | What the window shows: the inbox as groups of rows, the strip of the selected row, the hints. |
//! | [`ChangeView`] | What the selected row changes: its files as a tree, and the diff of the file I am at, laid out. |
//! | [`ChangedFiles`], [`DiffStyle`] | What a row changes, as the state is told, and how I want a diff laid out. |
//! | [`Connection`] | Whether the inbox is live, and why not. |
//! | [`KEYMAP`], [`Binding`] | Which key runs which command, and where. |
//! | [`fixtures`] | An inbox to show without a daemon, as values of review's wire types, and what its rows change. |
//!
//! The inbox is review's, as `komrade_review_api` holds it: the state keeps what the stream brought, and decides
//! nothing about a row beyond how it is listed.
//!
//! ```
//! use komrade_hq_state::{Command, Hq, Input, fixtures};
//!
//! let mut hq = Hq::new();
//! hq.handle(Input::Review(fixtures::snapshot()), fixtures::as_of());
//! hq.handle(Input::Command(Command::NextRow), fixtures::as_of());
//!
//! let view = hq.view();
//! let mut rows = view.inbox.groups.iter().flat_map(|group| &group.rows);
//! let selected = rows.find(|row| row.selected).expect("a row is selected");
//! assert_eq!(selected.title, "operations");
//! assert_eq!(selected.number, Some(104));
//! ```

mod arrange;
mod change;
mod files;
pub mod fixtures;
mod hq;
mod keymap;
mod view;

pub use arrange::Filter;
pub use change::{ChangeView, CodeCell, CodeRow, DiffView, FileView, FilesView, HunkView, TreeRow};
pub use files::{ChangedFiles, DiffStyle, SPLIT_FROM_COLUMNS, UnseenLines};
pub use hq::{Command, Connection, Effect, Hq, InboxMessage, Input, Refusal};
pub use keymap::{Binding, Focus, Hint, KEYMAP};
pub use view::{
    BranchView, ChecksMark, ChecksView, Empty, GroupView, Guide, InboxView, RowIcon, RowView,
    SearchView, StackView, Strip, View,
};

/// The words of a diff that the view is made of: they are `komrade_review_diff`'s, and the shell draws them.
pub use komrade_review_diff::{FileStatus, Layout, LineKind, LineRange};
