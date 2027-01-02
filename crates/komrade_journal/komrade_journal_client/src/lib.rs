//! A typed client of the journal on the control plane: its last entries, as they are now or as more come.
//!
//! It re-exports the types of `komrade_journal_api` that its methods name, so its callers depend on it alone.
//!
//! ```no_run
//! use komrade_control_client::{ControlClient, ControlClientConfiguration};
//! use komrade_journal_client::{JournalClient, words};
//!
//! # async fn print() {
//! let configuration = ControlClientConfiguration::new("/run/user/1000/komrade/daemon.sock");
//! let control = ControlClient::new(configuration).expect("a client");
//! match JournalClient::new(control).tail().await {
//!     Ok(tail) => {
//!         for entry in &tail.entries {
//!             println!("{} {}", words::who(entry.actor.as_ref()), words::what(entry, &chrono::Utc));
//!         }
//!     }
//!     Err(error) => println!("{error}"),
//! }
//! # }
//! ```
//!
//! Whoever follows the journal over streams that break off holds a [`Following`](following::Following), which says what
//! to show and what to [read](JournalClient::read) first.
//!
//! # IO
//!
//! It does none of its own: it calls `komrade_control_client`. [`following`] is sans-IO.

pub mod following;

use komrade_control_client::{ControlClient, LiveStream, SendError, StreamError};

pub use komrade_journal_api::{
    Actor, AgentStatus, AskOutcome, AskedBecause, Budget, Class, EntriesAfter, Entry,
    ForgeQuestion, Head, Journal, JournalChange, Keeping, Kind, MessageKind, Points,
    PullRequestBecame, ReadAfter, ReadAfterError, Refusal, RepliesTo, Subject, Tail, Timestamp,
    UnreadableEntry, Verdict, WaitsFor, words,
};
pub use komrade_kernel::{EntryId, EntryIdError, JournalId};

/// A client of the journal, over a client of the control plane. A clone shares its connections.
#[derive(Debug, Clone)]
pub struct JournalClient {
    control: ControlClient,
}

impl JournalClient {
    pub fn new(control: ControlClient) -> Self {
        Self { control }
    }

    /// Follows the journal: the entries that the daemon holds first, then each new one.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow`] says.
    pub async fn follow(&self) -> Result<LiveStream<Journal>, StreamError> {
        let stream = self.control.follow().await;
        stream.map_err(|error| (*error).clone())
    }

    /// The entries after `after`, the oldest first: as many as one answer has, and up to which one.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn read(
        &self,
        after: EntryId,
    ) -> Result<Result<EntriesAfter, ReadAfterError>, SendError> {
        let answer = self.control.send(ReadAfter { after }).await;
        answer.map_err(|error| (*error).clone())
    }

    /// The entries that the daemon holds now.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::snapshot`] says.
    pub async fn tail(&self) -> Result<Tail, StreamError> {
        let tail = self.control.snapshot::<Journal>().await;
        tail.map_err(|error| (*error).clone())
    }
}
