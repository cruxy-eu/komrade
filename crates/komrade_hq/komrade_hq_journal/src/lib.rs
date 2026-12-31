//! The journal, as a feature of komrade HQ: what happened, the newest first, and the entry that I opened.
//!
//! `docs/specs/domains/journal.md` describes it, under "In HQ". [`JournalState`] is handed the live state of the journal
//! while its place is in front, and holds none of it otherwise. The view is the module `ui`, behind the feature `ui`.
//!
//! | Type | Is |
//! |---|---|
//! | [`JournalState`] | The state: [`JournalState::handle`] takes a [`JournalInput`] and returns [`JournalEvent`]s. |
//! | [`JournalView`], [`OpenView`], [`Kept`] | What the place shows, as plain values. |
//! | [`JournalCommand`], [`COMMANDS`] | What I do there, with its names and its keys. |
//! | [`Class`] | Whether an entry is a fact or komrade's own traffic. |
//! | [`lines`] | The entries under the days on which they happened. |
//! | [`words`] | What the window says of an entry. |

mod class;
mod commands;
pub mod fixtures;
mod lines;
mod state;
#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;
pub mod words;

pub use class::Class;
pub use commands::COMMANDS;
pub use lines::{Line, lines};
pub use state::{
    JournalCommand, JournalEvent, JournalInput, JournalMessage, JournalState, JournalView, Kept,
    Older, OpenView, ReadingAt, Sight,
};
