//! The journal, as a feature of komrade HQ: what happened, the newest first, and the entry that I opened.
//!
//! `docs/specs/domains/journal.md` describes it, under "In HQ". [`JournalState`] is handed the live state of the journal
//! while its place is in front, and holds none of it otherwise. The view is the module `ui`, behind the feature `ui`.
//!
//! | Type | Is |
//! |---|---|
//! | [`JournalState`] | The state: [`JournalState::handle`] takes a [`JournalInput`] and returns [`JournalEvent`]s. |
//! | [`JournalView`], [`Selected`], [`OpenView`], [`Kept`] | What the place shows, as plain values. |
//! | [`JournalCommand`], [`COMMANDS`] | What I do there, with its names and its keys. |
//! | [`Filter`] | Which entries are listed. |
//! | [`lines`] | The entries under the days on which they happened. |
//! | [`words`] | What the window says of an entry. |

mod commands;
mod filter;
pub mod fixtures;
mod lines;
mod state;
#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;
pub mod words;

pub use commands::{COMMANDS, FIELD_KEYS};
pub use filter::{Filter, Shown};
pub use lines::{Line, lines};
pub use state::{
    JournalCommand, JournalEvent, JournalInput, JournalMessage, JournalState, JournalView, Kept,
    Older, OpenView, ReadingAt, Selected, Sight,
};
