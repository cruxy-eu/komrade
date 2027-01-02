//! The journal inside a daemon.
//!
//! Whoever hosts the features [records](JournalServer::record) what happened, and the control server mounts the journal
//! as a feature: its last entries and what is left at each forge as live state, and the operation that reads those before. Both are for me alone: no
//! session and no Komrade.
//!
//! The journal is behind a lock, because recording waits for nothing: an entry has its number and its moment when
//! `record` returns. What it publishes goes out under that lock, so the revisions of the live stream have the order of the
//! numbers. A task does what it wants of its store, one thing at a time, and says what came of it. A store that hangs
//! holds up that task alone: nobody is shown an entry meanwhile, and whoever records one does not notice.
//!
//! # IO
//!
//! This crate is part of the IO edge: it asks the system what time it is, and runs a task on Tokio.
//! The mapping to the wire is sans-IO code.

mod wire;

use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use chrono::Utc;
use komrade_control_api::{Actor, Revision, RunId, Snapshot};
use komrade_control_server::{FeatureServer, MayFollow, Publisher, Reply, SnapshotResult};
use komrade_journal::{
    Entry, EntryNumber, Happened, Input, Journal, JournalConfig, JournalStore, JournalStoreError,
    JournalStores, Keep, Keeping, KeptEntry, KeptJournal, Output, Page, READ_AT_ONCE, Timestamp,
};
use komrade_journal_api::{
    EntriesAfter, JournalChange, JournalOperation, ReadAfter, ReadAfterError, Tail,
};
use komrade_kernel::{EntryId, JournalId};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

/// When a journal that is not available as the daemon starts is loaded again.
const LOAD_AGAIN: ExponentialBuilder = ExponentialBuilder::new()
    .with_min_delay(Duration::from_millis(50))
    .with_max_delay(LONGEST_DELAY)
    .without_max_times();
const LONGEST_DELAY: Duration = Duration::from_millis(500);
const LOAD_WITHIN: Duration = Duration::from_secs(2);

/// The journal of a daemon. A clone is the same journal.
#[derive(Clone)]
pub struct JournalServer {
    shared: Arc<Shared>,
    /// The entries that the store has after one of them, [`READ_AT_ONCE`] at most.
    kept_after: Arc<KeptAfter>,
    run: RunId,
}

type KeptAfter = dyn Fn(EntryId) -> Pin<Box<dyn Future<Output = Result<Option<Page>, JournalStoreError>> + Send>>
    + Send
    + Sync;

struct Shared {
    held: Mutex<Held>,
    publisher: Publisher<JournalChange>,
    jobs: mpsc::UnboundedSender<Job>,
}

struct Held {
    journal: Journal,
    /// That of the last change that was published.
    revision: Revision,
    /// Whoever waits until the journal has stopped.
    stopping: Vec<oneshot::Sender<Lost>>,
}

/// How many entries are not kept, and never will be.
type Lost = u64;

/// What the journal wants of the task. It never wants a second thing before it heard of the first, but for a
/// [`Job::WakeIn`], which a stop overtakes.
enum Job {
    Save {
        journal: JournalId,
        entries: Vec<Entry>,
    },
    Cut {
        journal: JournalId,
        keep: Keep,
        now: Timestamp,
    },
    WakeIn(Duration),
}

impl JournalServer {
    /// The journal that is kept in `stores`, or a new one with the ID `fresh`. Its first entry says that the daemon
    /// started. The snapshots of its live state name `run`, the run of the daemon.
    ///
    /// # Errors
    ///
    /// [`LoadJournalError`] when what is kept is not there after two seconds: a run without it would give its numbers
    /// again, and keep nothing.
    pub async fn start<S: JournalStores + 'static>(
        stores: S,
        config: JournalConfig,
        fresh: JournalId,
        run: RunId,
    ) -> Result<Self, LoadJournalError> {
        let stores = Arc::new(stores);
        let journal = match load(&*stores, config.tail.get()).await? {
            Some(kept) => {
                warn_of_unreadable(&kept);
                Journal::after(config, kept)
            }
            None => Journal::new(config, fresh),
        };
        let (jobs, wanted) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            held: Mutex::new(Held {
                journal,
                revision: Revision::INITIAL,
                stopping: Vec::new(),
            }),
            publisher: Publisher::new(),
            jobs,
        });
        // Without the task nothing new would be shown, and a follower would not know.
        let closing = shared.publisher.close_on_panic();
        let work = work(Arc::clone(&stores), wanted, Arc::downgrade(&shared));
        tokio::spawn(async move {
            let _closing = closing;
            work.await;
        });
        shared.tell(Input::Started);
        Ok(Self {
            shared,
            kept_after: Arc::new(move |after| {
                let stores = Arc::clone(&stores);
                Box::pin(async move {
                    let number = Some(EntryNumber::new(after.number()));
                    let store = stores.journal();
                    store.page(after.journal(), number, READ_AT_ONCE).await
                })
            }),
            run,
        })
    }

    /// Makes what happened the next entry, of this moment. It waits for no store and no follower.
    pub fn record(&self, happened: Happened) {
        self.shared.tell(Input::Happened(Box::new(happened)));
    }

    /// The entries after `after`, of those that are shown. The store is asked while entries go on to be recorded and saved.
    ///
    /// # Errors
    ///
    /// [`ReadAfterError`], but for [`NotYours`](ReadAfterError::NotYours): this asks nobody who they are.
    pub async fn read(&self, after: EntryId) -> Result<EntriesAfter, ReadAfterError> {
        let reading = self.shared.held().journal.read_after(&after);
        let reading = reading.map_err(|error| wire::not_read_after(error, &after))?;
        let journal = after.journal().clone();
        let page = if reading.needs_store() {
            let page = (self.kept_after)(after).await;
            page.map_err(|error| ReadAfterError::NotRead {
                reason: error.to_string(),
            })?
        } else {
            None
        };
        Ok(wire::entries_after(&journal, reading.answer(page)))
    }

    /// Saves what is not kept yet, once, for `within` at most.
    pub async fn stop(&self, within: Duration) {
        let (stopped, waits) = oneshot::channel();
        self.shared.held().stopping.push(stopped);
        self.shared.tell(Input::Stop);
        match tokio::time::timeout(within, waits).await {
            Ok(Ok(0) | Err(_)) => {}
            Ok(Ok(lost)) => {
                tracing::warn!(
                    lost,
                    "the last entries of the journal are lost: they could not be saved"
                );
            }
            Err(_) => {
                let waiting = self.shared.held().journal.unsaved();
                tracing::warn!(
                    waiting,
                    "the last entries of the journal may be lost: the archive took too long"
                );
            }
        }
    }
}

/// A journal does not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what is kept of the journal is not there to go on from: {reason}")]
pub struct LoadJournalError {
    pub reason: String,
}

/// What is kept in `stores`, after [`LOAD_WITHIN`] at most. A load that ends after that is of no use to anybody.
async fn load<S: JournalStores>(
    stores: &S,
    tail: usize,
) -> Result<Option<KeptJournal>, LoadJournalError> {
    let last_try = Instant::now() + LOAD_WITHIN - LONGEST_DELAY;
    let loading = (|| stores.journal().load(tail))
        .retry(LOAD_AGAIN)
        .when(|error| {
            matches!(error, JournalStoreError::Unavailable { .. }) && Instant::now() < last_try
        })
        .notify(|error, wait| tracing::debug!(%error, ?wait, "the journal is loaded again"));
    let Ok(loaded) = tokio::time::timeout(LOAD_WITHIN, loading).await else {
        let seconds = LOAD_WITHIN.as_secs();
        return Err(LoadJournalError {
            reason: format!("the archive did not answer within {seconds} seconds"),
        });
    };
    loaded.map_err(|error| LoadJournalError {
        reason: error.to_string(),
    })
}

fn warn_of_unreadable(kept: &KeptJournal) {
    for entry in &kept.tail {
        if let KeptEntry::Unreadable { number, reason, .. } = entry {
            tracing::warn!(%number, %reason, "an entry of the journal cannot be read, and is left out");
        }
    }
}

impl Shared {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the journal `input`, and does what it says or has the task do it.
    fn tell(&self, input: Input) {
        let mut held = self.held();
        for output in held.journal.handle(input, Utc::now()) {
            let job = match output {
                Output::Publish(entry) => {
                    let entry = Box::new(wire::entry(&entry));
                    self.publish(&mut held, JournalChange::EntryAdded { entry });
                    continue;
                }
                Output::Budget(budget) => {
                    let budget = wire::budget(&budget);
                    self.publish(&mut held, JournalChange::BudgetChanged { budget });
                    continue;
                }
                Output::Refuses(refusal) => {
                    let refusal = wire::refusal(&refusal);
                    self.publish(&mut held, JournalChange::ForgeRefuses { refusal });
                    continue;
                }
                Output::AnswersAgain(host) => {
                    self.publish(&mut held, JournalChange::ForgeAnswersAgain { host });
                    continue;
                }
                Output::Keeping(keeping) => {
                    match &keeping {
                        Keeping::Kept => tracing::info!("the journal is kept again"),
                        Keeping::NotKept { reason } => {
                            tracing::warn!(%reason, "what happens now is not kept in the journal");
                        }
                    }
                    let keeping = wire::keeping(&keeping);
                    self.publish(&mut held, JournalChange::KeepingChanged { keeping });
                    continue;
                }
                Output::Stopped { lost } => {
                    for stopped in held.stopping.drain(..) {
                        let _ = stopped.send(lost);
                    }
                    continue;
                }
                Output::Save(entries) => Job::Save {
                    journal: held.journal.id().clone(),
                    entries,
                },
                Output::Cut { keep, now } => Job::Cut {
                    journal: held.journal.id().clone(),
                    keep,
                    now,
                },
                Output::WakeIn(pause) => Job::WakeIn(pause.to_std().unwrap_or_default()),
            };
            // The task lives for as long as this does.
            let _ = self.jobs.send(job);
        }
    }

    fn publish(&self, held: &mut Held, change: JournalChange) {
        held.revision = held.revision.next();
        self.publisher.publish(held.revision, change);
    }
}

/// Does what the journal wants of its store and of the clock, until nobody has the journal any more.
async fn work<S: JournalStores>(
    stores: Arc<S>,
    mut wanted: mpsc::UnboundedReceiver<Job>,
    shared: Weak<Shared>,
) {
    let mut wakes_at: Option<Instant> = None;
    loop {
        let job = tokio::select! {
            job = wanted.recv() => job,
            () = sleep_until(wakes_at) => {
                wakes_at = None;
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                shared.tell(Input::TimePassed);
                continue;
            }
        };
        let Some(job) = job else {
            return;
        };
        wakes_at = None;
        let came_of_it = match job {
            Job::Save { journal, entries } => {
                match stores.journal().append(&journal, &entries).await {
                    Ok(()) => Input::Saved,
                    Err(error) => {
                        if let JournalStoreError::NotWritable { .. } = error {
                            tracing::error!(%error, "an entry of the journal is left out");
                        }
                        Input::SaveFailed(error)
                    }
                }
            }
            Job::Cut { journal, keep, now } => {
                match stores.journal().cut(&journal, keep, now).await {
                    Ok(cut) => Input::CutDone(cut),
                    Err(error) => {
                        tracing::warn!(%error, "old entries of the journal are still there");
                        Input::CutFailed
                    }
                }
            }
            Job::WakeIn(pause) => {
                wakes_at = Some(Instant::now() + pause);
                continue;
            }
        };
        let Some(shared) = shared.upgrade() else {
            return;
        };
        shared.tell(came_of_it);
    }
}

async fn sleep_until(moment: Option<Instant>) {
    match moment {
        Some(moment) => tokio::time::sleep_until(moment).await,
        None => std::future::pending().await,
    }
}

impl FeatureServer for JournalServer {
    type Feature = komrade_journal_api::Journal;

    async fn carry_out(&self, actor: Actor, operation: JournalOperation) -> Reply {
        let JournalOperation::Read(ReadAfter { after }) = operation;
        Reply::of::<ReadAfter>(match actor {
            Actor::Me => self.read(after).await,
            Actor::Session { .. } => Err(ReadAfterError::NotYours),
        })
    }

    /// It names the mail, the branches and the sessions of every project, which are not for an agent.
    fn may_follow(&self, actor: &Actor) -> MayFollow {
        match actor {
            Actor::Me => MayFollow::Yes,
            Actor::Session { .. } => MayFollow::No,
        }
    }

    async fn snapshot(&self) -> SnapshotResult<Tail> {
        let held = self.shared.held();
        Ok(Snapshot {
            run: self.run,
            revision: held.revision,
            state: wire::tail(&held.journal),
        })
    }

    fn publisher(&self) -> &Publisher<JournalChange> {
        &self.shared.publisher
    }

    /// The journal records while nobody follows it.
    fn followers_changed(&self, _: usize) {}
}
