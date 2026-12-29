//! The list of komrade HQ: every workspace under the heading of its place, with its pull requests and its sessions,
//! the selection, the search, and the inbox as a filter.
//!
//! `docs/specs/domains/hq.md` describes the app, and this crate is one feature of it, whole: its state, and the
//! view that draws that state.
//! [`InboxState`] takes what I did in the list and what review and the sessions said, and answers with what happened that the rest
//! of the app may care about: its [`InboxEvent`]s. It names no other feature, and the app routes its events.
//! What the window shows of it now is its [`InboxView`].
//!
//! | Type | Is |
//! |---|---|
//! | [`InboxState`] | The inbox of one window. |
//! | [`InboxInput`], [`InboxCommand`] | What reaches it: a message of review or of the sessions, what waits for me in my mail, and what I did. |
//! | [`InboxEvent`], [`SelectedRow`] | What happened in it: the selection came to another row, the keys went into the search field or left it, a line of Display options changed, I went into the selected tile or chose a session or a worktree to adopt, or I asked for the page of those in the palette. |
//! | [`AdoptionOutcome`] | What came of adopting a worktree. |
//! | [`WorkspaceEnd`], [`QuestionView`], [`EndOutcome`] | Archiving or removing the open workspace, the question before it, and what came of it. |
//! | [`Filter`], [`DisplayOptions`], [`Show`], [`ChangedIn`] | `All`, or `Inbox` for what needs me, and the lines of Display options, which the app keeps. |
//! | [`Waiting`] | How many things need me in each project, also in one that the list is not about. |
//! | [`WaitingMail`], [`MailCard`] | A message that waits for me, and the card for those whose session is on no other. |
//! | [`InboxView`] | What the window shows: the groups with their headings and tiles, and what the main area is about. |
//! | [`COMMANDS`], [`FIELD_KEYS`] | The commands of the inbox by their names, with their keys and when each can be done, and the keys that leave its search field. |
//! | [`words`] | What the view says in words. |
//! | [`fixtures`] | An inbox and its sessions to show without a daemon, as values of the wire types. |
//! | `ui` | The view, drawn with gpui, behind the feature `ui`. |
//!
//! The rows are review's, as `komrade_review_api` holds them, and a row names its sessions: what each of them is comes
//! from the list of sessions of `komrade_sessions_api`, by its ID. The state keeps what both streams brought, and
//! decides nothing about a row beyond how it is listed.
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
//! // The first tile is selected, and the next one is the one stacked on it.
//! assert_eq!(selected.title, "feat(orders): orders, parcels and the feed port");
//! assert_eq!(selected.lines[0].number.as_deref(), Some("#105"));
//! ```
//!
//! # IO
//!
//! Without the feature `ui` this crate is sans-IO. The feature adds the module `ui`, which draws with gpui.

mod adding;
mod adopting;
mod apart;
mod arrange;
mod asked;
mod commands;
mod ending;
pub mod fixtures;
mod homes;
mod mail;
mod offers;
mod sessions;
mod signs;
mod state;
mod tiles;
mod view;
pub mod words;

#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;

pub use adding::AdditionOutcome;
pub use adopting::AdoptionOutcome;
pub use arrange::{ChangedIn, DisplayOptions, Filter, Folding, HeadingId, Show, Waiting};
pub use asked::Asked;
pub use commands::{COMMANDS, FIELD_KEYS};
pub use ending::{
    Answer, AnswerView, Came, EndOutcome, EndingSession, Held, QuestionCommand, QuestionView,
    Toward, WorkspaceEnd,
};
pub use mail::{MailCard, WaitingMail};
pub use signs::Sign;
pub use state::{
    InboxCommand, InboxEvent, InboxInput, InboxMessage, InboxState, LEFT_OUT, SelectedRow,
    SessionsMessage,
};
pub use tiles::Under;
pub use view::{
    AgentView, ChangeLine, ChecksMark, Dot, Empty, GroupView, Hangs, HeadingView, InboxView,
    LeftOut, LineView, NotAdoptedView, RowIcon, SearchView, Stands, TerminalView, TileKind,
    TileSession, TileView, Tone, UnderView,
};
