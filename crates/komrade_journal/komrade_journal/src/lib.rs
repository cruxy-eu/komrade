//! What happened on the machine of a daemon, numbered, as a state machine.
//!
//! Whoever hosts the features says what happened, as a [`Happened`]. The [`Journal`] gives it its number and its moment,
//! holds the last ones, and says when to save them, when to publish each and when to let old ones go. It knows no feature,
//! and what it says about itself is that the daemon started.
//!
//! An entry holds identifiers, counts, durations and closed choices, and never a text that somebody wrote: no title, no
//! prompt, no message, no path and no token. No field of it is a `String`; keep it so.
//!
//! What keeps the entries is a [`JournalStore`]. The next run goes on with the number after the last one that is kept.
//!
//! | Type | Is |
//! |---|---|
//! | [`Journal`] | The state machine: [`Journal::handle`] takes an [`Input`] and returns [`Output`]s. |
//! | [`JournalConfig`], [`TailLimit`] | How many entries it holds, and how long they are kept. |
//! | [`Keeping`] | Whether what happens now is kept. |
//! | [`Entry`], [`EntryNumber`] | What happened, with its place in the journal and when the daemon heard of it. |
//! | [`Budget`] | What a forge said was left, the last time that it did. |
//! | [`Refusal`] | Until when a forge answers nothing. |
//! | [`JournalStore`], [`JournalStores`] | Where the entries are kept, for as long as [`Keep`] says. |
//! | [`Reading`], [`EntriesAfter`] | What a reader is given of the entries after one of them. |
//! | [`Class`] | Whether a kind is a fact or komrade's own traffic. |
//! | [`Happened`] | [Who](Actor) did [what](Kind) [to what](Subject). |

mod budget;
mod contracts;
mod entry;
mod journal;
#[cfg(feature = "memory")]
mod memory;
mod reading;

pub use budget::{Budget, Refusal};
pub use contracts::{
    CUT_AT_ONCE, Cut, JournalStore, JournalStoreError, JournalStores, Keep, KeptEntry, KeptJournal,
    Page, Span,
};
pub use entry::{
    Actor, AgentStatus, AskOutcome, AskedBecause, Class, Entry, EntryNumber, ForgeQuestion,
    Happened, Head, Kind, MessageKind, Points, PullRequestBecame, RepliesTo, ReviewNumber, Subject,
    Verdict, WaitsFor,
};
pub use journal::{Input, Journal, JournalConfig, Keeping, Output, TailLimit, TailLimitError};
#[cfg(feature = "memory")]
pub use memory::MemoryJournalStore;
pub use reading::{EntriesAfter, READ_AT_ONCE, ReadAfterError, Reading};

/// A moment on the wall clock, in UTC, which the caller hands in: the journal never asks the system what time it is.
pub type Timestamp = chrono::DateTime<chrono::Utc>;
