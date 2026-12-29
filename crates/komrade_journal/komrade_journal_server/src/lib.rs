//! The journal inside a daemon.
//!
//! Whoever hosts the features [records](JournalServer::record) what happened, and the control server mounts the journal
//! as a feature: its last entries as live state, and no operation. I alone may follow it: no
//! session and no Komrade.
//!
//! The journal is behind a lock and not on a task of its own, because nothing in it waits. An entry is numbered and
//! published under that lock, so the revisions of the live stream have the order of the numbers.
//!
//! # IO
//!
//! This crate is part of the IO edge: it asks the system what time it is.
//! The mapping to the wire is sans-IO code.

mod wire;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::Utc;
use komrade_control_api::{Actor, Revision, RunId, Snapshot};
use komrade_control_server::{FeatureServer, MayFollow, Publisher, Reply, SnapshotResult};
use komrade_journal::{Happened, Input, Journal, JournalConfig, Output};
use komrade_journal_api::{JournalChange, JournalOperation, Tail};

/// The journal of a daemon. A clone is the same journal.
#[derive(Clone)]
pub struct JournalServer {
    held: Arc<Mutex<Held>>,
    publisher: Publisher<JournalChange>,
    run: RunId,
}

struct Held {
    journal: Journal,
    /// That of the last entry that was published.
    revision: Revision,
}

impl JournalServer {
    /// An empty journal. The snapshots of its live state name `run`, the run of the daemon.
    pub fn new(config: JournalConfig, run: RunId) -> Self {
        Self {
            held: Arc::new(Mutex::new(Held {
                journal: Journal::new(config),
                revision: Revision::INITIAL,
            })),
            publisher: Publisher::new(),
            run,
        }
    }

    /// Makes what happened the next entry, and publishes it. It waits for no follower.
    pub fn record(&self, happened: Happened) {
        let mut held = self.held();
        for output in held.journal.handle(Input::Happened(happened), Utc::now()) {
            match output {
                Output::Publish(entry) => {
                    held.revision = held.revision.next();
                    let entry = Box::new(wire::entry(&entry));
                    self.publisher
                        .publish(held.revision, JournalChange::EntryAdded { entry });
                }
            }
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl FeatureServer for JournalServer {
    type Feature = komrade_journal_api::Journal;

    async fn carry_out(&self, _: Actor, operation: JournalOperation) -> Reply {
        match operation {}
    }

    /// It names the mail, the branches and the sessions of every project, which are not for an agent.
    fn may_follow(&self, actor: &Actor) -> MayFollow {
        match actor {
            Actor::Me => MayFollow::Yes,
            Actor::Session { .. } => MayFollow::No,
        }
    }

    async fn snapshot(&self) -> SnapshotResult<Tail> {
        let held = self.held();
        Ok(Snapshot {
            run: self.run,
            revision: held.revision,
            state: wire::tail(&held.journal),
        })
    }

    fn publisher(&self) -> &Publisher<JournalChange> {
        &self.publisher
    }

    /// The journal records while nobody follows it.
    fn followers_changed(&self, _: usize) {}
}
