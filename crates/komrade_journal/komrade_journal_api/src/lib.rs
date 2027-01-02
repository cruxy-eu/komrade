//! What the journal says over the control plane, as types of its own.
//!
//! The feature `journal` has a live state, the last entries and what is left at each forge, and an operation that reads entries. I alone may follow it.
//!
//! | Type | Is |
//! |---|---|
//! | [`Journal`] | The feature, as the types that travel for it. |
//! | [`Tail`], [`JournalChange`] | The live state, and what one part of it is now. |
//! | [`Keeping`] | Whether what happens now is kept. |
//! | [`Budget`] | What a forge said was left, the last time that it did. |
//! | [`Refusal`] | Until when a forge answers nothing. |
//! | [`Entry`] | What happened: its number, its moment, [who](Actor) did it, [to what](Subject), its [`Class`] and its [`Kind`]. |
//! | [`words`] | An entry as one line, for whoever shows it. |
//!
//! A later version says more than this one knows. Each choice that may get another case has an `Unknown`, so the rest of
//! the entry is read all the same. A kind that exists only ever gets keys that may be missing.
//! No kind has a key that is named as a field of [`Entry`], because both stand on one map.

mod entry;
mod operation;
mod tail;
pub mod words;

pub use entry::{
    Actor, AgentStatus, AskOutcome, AskedBecause, Class, Entry, ForgeQuestion, Head, Kind,
    MessageKind, Points, PullRequestBecame, RepliesTo, Subject, Verdict, WaitsFor,
};
pub use operation::{EntriesAfter, JournalOperation, ReadAfter, ReadAfterError, UnreadableEntry};
pub use tail::{Budget, JournalChange, Keeping, Refusal, Tail};

use komrade_control_api::Feature;

pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// The journal, as a feature of the control plane: `/api/journal/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Journal;

impl Feature for Journal {
    const NAME: &'static str = "journal";
    type Operation = JournalOperation;
    type State = Tail;
    type Change = JournalChange;
}
