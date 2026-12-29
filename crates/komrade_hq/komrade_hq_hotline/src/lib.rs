//! What waits for my answer, as a feature of komrade HQ: the questions and the escalations to me, the sessions that ask
//! for a permission, and the questions whose agent went on without me.
//!
//! `docs/specs/domains/hq.md` describes it, as the Hotline and the Briefing. [`HotlineState`] follows my mailbox and the
//! sessions, as the daemon says them, and puts what waits in its order. The place lists it, and opens a question in its
//! safehouse. The view is the module `ui`, behind the feature `ui`.
//!
//! | Type | Is |
//! |---|---|
//! | [`HotlineState`] | The state: [`HotlineState::handle`] takes a [`HotlineInput`] and returns [`HotlineEvent`]s. |
//! | [`HotlineView`], [`RowView`], [`Group`] | What waits, as plain values in their order. |
//! | [`Shown`], [`HotlineCommand`], [`COMMANDS`] | Where the place is, what I do there, and its names and keys. |
//! | [`Version`], [`Left`] | Whether the question of a row is another one than I found there, and why a row is over. |
//! | [`NoText`] | Why the text of a question that my mailbox left out is not there, once the daemon was asked for it. |
//! | [`Item`], [`ItemId`], [`Blocked`] | One thing that waits for me, and what names it. |
//! | [`Decided`], [`Closer`] | Whether it can be decided on its row, and why not. |
//! | [`Standing`] | Whether its agent stands still. |
//! | [`fixtures`] | Questions to show without a daemon. |

mod commands;
pub mod fixtures;
mod item;
mod order;
mod place;
mod state;
mod texts;
#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;
pub mod words;

pub use commands::COMMANDS;
pub use item::{Blocked, Closer, Decided, Item, ItemId, Standing};
pub use order::Group;
pub use state::{
    HotlineCommand, HotlineEvent, HotlineInput, HotlineState, HotlineView, Left, MailMessage,
    NoText, NoTextYet, NotKnown, RowView, SessionsMessage, Shown, Version,
};
