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
//! | [`InboxEvent`], [`SelectedRow`] | What happened in it: the selection came to another row, the keys went into the search field or left it, a line of Display options changed, I chose to open the session of the selected row, or a worktree to adopt. |
//! | [`AdoptionOutcome`], [`AdoptionNotice`] | What came of adopting a worktree, and what the window says of one that was refused or has a warning. |
//! | [`Filter`], [`DisplayOptions`], [`Show`], [`ChangedIn`] | `Unread` or `All`, and the lines of Display options, which the app keeps. |
//! | [`InboxView`] | What the window shows: the inbox as groups of tiles, the strip of the selected row, where the selection is. |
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
//! inbox.handle(InboxInput::Review(fixtures::snapshot()), fixtures::as_of());
//! inbox.handle(InboxInput::Command(InboxCommand::NextRow), fixtures::as_of());
//!
//! let view = inbox.view();
//! let mut tiles = view.groups.iter().flat_map(|group| group.tiles());
//! let selected = tiles.find(|tile| tile.selected).expect("a tile is selected");
//! // `Unread` lists the unread items, whole: the first is selected, and the next tile is the one stacked on it.
//! assert_eq!(selected.title, "feat(orders): orders, parcels and the feed port");
//! assert_eq!(selected.lines[0].number.as_deref(), Some("#105"));
//! ```
//!
//! # IO
//!
//! Without the feature `ui` this crate is sans-IO. The feature adds the module `ui`, which draws with gpui.

mod adopting;
mod apart;
mod arrange;
pub mod fixtures;
mod keymap;
mod state;
mod tiles;
mod view;
pub mod words;

#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;

pub use adopting::{AdoptionNotice, AdoptionOutcome, AdoptionSays};
pub use arrange::{ChangedIn, DisplayOptions, Filter, FolderId, Folding, Show};
pub use keymap::KEYMAP;
pub use state::{
    InboxCommand, InboxEvent, InboxInput, InboxMessage, InboxState, LEFT_OUT, SelectedRow,
};
pub use tiles::Under;
pub use view::{
    BranchView, ChangeLine, ChecksMark, ChecksView, DisplayView, Dot, Empty, FolderView, GroupView,
    Hangs, InboxView, LeftOut, LineView, NotAdoptedMenu, NotAdoptedView, RowIcon, SearchView,
    SessionView, StackView, Strip, StripChoice, TileKind, TileSession, TileView, UnderView,
    WorktreeLine,
};
