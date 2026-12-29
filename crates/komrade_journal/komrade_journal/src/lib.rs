//! What happened on the machine of a daemon, numbered, as a state machine.
//!
//! Whoever hosts the features says what happened, as a [`Happened`]. The [`Journal`] gives it its number and its moment,
//! holds the last ones, and says to publish each. It knows no feature, and it says nothing about itself.
//!
//! An entry holds identifiers, counts, durations and closed choices, and never a text that somebody wrote: no title, no
//! prompt, no message, no path and no token. No field of it is a `String`; keep it so.
//!
//! What keeps the entries is a [`JournalStore`]. The daemon does not use one yet: they are gone when it stops, and the next
//! run numbers from 1 again.
//!
//! | Type | Is |
//! |---|---|
//! | [`Journal`] | The state machine: [`Journal::handle`] takes an [`Input`] and returns [`Output`]s. |
//! | [`JournalConfig`], [`TailLimit`] | How many entries it holds. |
//! | [`Entry`], [`EntryNumber`] | What happened, with its place in the journal and when the daemon heard of it. |
//! | [`JournalStore`], [`JournalStores`] | Where the entries are kept, for as long as [`Keep`] says. |
//! | [`Happened`] | [Who](Actor) did [what](Kind) [to what](Subject). |

mod contracts;
mod entry;
mod journal;
#[cfg(feature = "memory")]
mod memory;

pub use contracts::{
    CUT_AT_ONCE, Cut, JournalStore, JournalStoreError, JournalStores, Keep, KeptEntry, KeptJournal,
    Page, Span,
};
pub use entry::{
    Actor, AgentStatus, AskOutcome, AskedBecause, Entry, EntryNumber, ForgeQuestion, Happened,
    Head, Kind, MessageKind, Points, PullRequestBecame, Subject, WaitsFor,
};
pub use journal::{Input, Journal, JournalConfig, Output, TailLimit, TailLimitError};
#[cfg(feature = "memory")]
pub use memory::MemoryJournalStore;

/// A moment on the wall clock, in UTC, which the caller hands in: the journal never asks the system what time it is.
pub type Timestamp = chrono::DateTime<chrono::Utc>;
