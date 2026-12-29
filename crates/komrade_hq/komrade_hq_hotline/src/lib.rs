//! What waits for my answer, as a feature of komrade HQ: the questions and the escalations to me, the sessions that ask
//! for a permission, and the questions whose agent went on without me.
//!
//! `docs/specs/domains/hq.md` describes it, as the Hotline and the Briefing. [`HotlineState`] follows my mailbox and the
//! sessions, as the daemon says them, and puts what waits in its order. It has no view yet: the app shows how many wait.
//!
//! | Type | Is |
//! |---|---|
//! | [`HotlineState`] | The state: [`HotlineState::handle`] takes a [`HotlineInput`] and returns [`HotlineEvent`]s. |
//! | [`HotlineView`], [`RowView`], [`Group`] | What waits, as plain values in their order. |
//! | [`Item`], [`ItemId`], [`Blocked`] | One thing that waits for me, and what names it. |
//! | [`Decided`], [`Closer`] | Whether it can be decided on its row, and why not. |
//! | [`Standing`] | Whether its agent stands still. |
//! | [`fixtures`] | Questions to show without a daemon. |

pub mod fixtures;
mod item;
mod order;
mod state;
mod texts;

pub use item::{Blocked, Closer, Decided, Item, ItemId, Standing};
pub use order::Group;
pub use state::{
    HotlineEvent, HotlineInput, HotlineState, HotlineView, MailMessage, RowView, SessionsMessage,
};
