//! The journal, as a feature of komrade HQ: what happened, the newest first, and the entry that I opened.
//!
//! `docs/specs/domains/journal.md` describes it, under "In HQ". [`JournalState`] is handed the live state of the journal
//! while its place is in front, and holds none of it otherwise. The view is the module `ui`, behind the feature `ui`.
//!
//! | Type | Is |
//! |---|---|
//! | [`JournalState`] | The state: [`JournalState::handle`] takes a [`JournalInput`] and returns [`JournalEvent`]s. |
//! | [`JournalView`], [`Selected`], [`OpenView`], [`Kept`] | What the place shows, as plain values. |
//! | [`Conversation`], [`Way`] | What was written around an open message, and where an entry leads. |
//! | [`JournalCommand`], [`COMMANDS`] | What I do there, with its names and its keys. |
//! | [`Filter`], [`Menu`] | Which entries are listed, and the choices of a column. |
//! | [`lines`] | The entries under the days on which they happened. |
//! | [`forge`] | What is left at a forge, and what it was asked. |
//! | [`words`] | What the window says of an entry. |

mod commands;
mod conversation;
mod filter;
pub mod fixtures;
pub mod forge;
mod lines;
mod state;
#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;
mod ways;
pub mod words;

pub use commands::{COMMANDS, FIELD_KEYS};
pub use conversation::{Begins, Conversation, Said};
pub use filter::{Choice, Column, Filter, Listed, Menu, Shown, Topic, Within};
pub use lines::{Line, lines};
pub use state::{
    JournalCommand, JournalEvent, JournalInput, JournalMessage, JournalState, JournalView, Kept,
    Older, OpenView, ReadingAt, Selected, Sight,
};
pub use ways::Way;
