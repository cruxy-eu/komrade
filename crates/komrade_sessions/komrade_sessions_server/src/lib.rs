//! The sessions as a feature of the control plane, inside a daemon.
//!
//! [`SessionsServer`] is the `FeatureServer` that the control plane mounts under `sessions`.
//! It carries out each operation through the [`SessionsContext`] it is handed: the daemon's works with
//! `komrade_machine`, as the CLI does, and `komrade-dev`'s has seeded sessions that run nowhere.
//! It holds no logic of sessions: it says what the list of its context is, and what of it is another one.
//!
//! # How it notices what it did not do
//!
//! The CLI and the session picker start and end sessions without the daemon, and so does anyone who types `tmux`.
//! Nothing tells the daemon, so it looks while someone follows the live state: when they start,
//! after each operation, and every [`LOOK_EVERY`]. What changed outside the daemon is seen that much later at
//! most. When nobody follows it never looks, and no look counts as activity of the daemon.
//! Nothing is decided on what a look saw: an operation reads the sessions itself.
//!
//! # IO
//!
//! What a context does is its own: this crate awaits it, and runs the task that looks, on Tokio.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use komrade_control_api::{Revision, RunId, Snapshot};
use komrade_control_server::{FeatureServer, Publisher, Reply, SnapshotError};
use komrade_kernel::SessionId;
use komrade_sessions_api::{
    EndSession, EndSessionError, OpenSession, OpenSessionError, Opened, RenameSession,
    RenameSessionError, Session, SessionList, SessionListChange, Sessions, SessionsOperation,
    StartSession, StartSessionError,
};
use tokio::task::JoinHandle;

/// How long the sessions are not looked at while someone follows them.
pub const LOOK_EVERY: Duration = Duration::from_secs(5);

/// The sessions of a machine, as the feature reaches them.
pub trait SessionsContext: Send + Sync + 'static {
    /// The sessions as they are now, read again each time, and sorted by ID.
    fn list(&self) -> impl Future<Output = Result<SessionList, ListSessionsError>> + Send;

    /// Starts a session in a directory that is there. Nothing shows it.
    ///
    /// # Errors
    ///
    /// The case of [`StartSessionError`] that kept it from being started.
    fn start(
        &self,
        start: StartSession,
    ) -> impl Future<Output = Result<Session, StartSessionError>> + Send;

    /// Shows the session `id` in the terminal that shows tmux, and brings that terminal to the front.
    /// A session whose tmux session is gone is started again in its directory first.
    ///
    /// # Errors
    ///
    /// The case of [`OpenSessionError`] that kept it from being shown.
    fn open(&self, id: SessionId) -> impl Future<Output = Result<Opened, OpenSessionError>> + Send;

    /// Gives a session another name in its place.
    ///
    /// # Errors
    ///
    /// The case of [`RenameSessionError`] that kept it from being renamed.
    fn rename(
        &self,
        rename: RenameSession,
    ) -> impl Future<Output = Result<Session, RenameSessionError>> + Send;

    /// Ends the session `id`, and returns it as it was. Its directory stays.
    ///
    /// # Errors
    ///
    /// The case of [`EndSessionError`] that kept it from being ended.
    fn end(&self, id: SessionId) -> impl Future<Output = Result<Session, EndSessionError>> + Send;
}

/// Why the sessions could not be listed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the sessions could not be listed: {reason}")]
pub struct ListSessionsError {
    pub reason: String,
}

/// The sessions on the control plane, over the context `C`. A clone shares its context and its live state.
pub struct SessionsServer<C> {
    shared: Arc<Shared<C>>,
    look_every: Duration,
}

struct Shared<C> {
    context: C,
    run: RunId,
    publisher: Publisher<SessionListChange>,
    /// Held during a look, so that looks and their revisions follow each other.
    seen: tokio::sync::Mutex<Seen>,
    /// The task that looks, while someone follows.
    looking: Mutex<Option<JoinHandle<()>>>,
}

/// The live state as it was last published.
struct Seen {
    list: SessionList,
    revision: Revision,
}

impl<C> Clone for SessionsServer<C> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
            look_every: self.look_every,
        }
    }
}

impl<C: SessionsContext> SessionsServer<C> {
    /// The feature over `context`, in the run `run` of the daemon.
    pub fn new(context: C, run: RunId) -> Self {
        Self {
            shared: Arc::new(Shared {
                context,
                run,
                publisher: Publisher::new(),
                seen: tokio::sync::Mutex::new(Seen {
                    list: SessionList::default(),
                    revision: Revision::INITIAL,
                }),
                looking: Mutex::new(None),
            }),
            look_every: LOOK_EVERY,
        }
    }

    /// The same feature, which looks at the sessions every `interval` while someone follows, for a test that does
    /// not wait for [`LOOK_EVERY`].
    pub fn looking_every(self, interval: Duration) -> Self {
        Self {
            look_every: interval,
            ..self
        }
    }
}

impl<C: SessionsContext> Shared<C> {
    /// Reads the sessions, publishes what is another one, and returns the live state.
    async fn look(&self) -> Result<Snapshot<SessionList>, ListSessionsError> {
        let mut seen = self.seen.lock().await;
        let now = self.context.list().await?;
        let changes = seen.list.changes_to(&now);
        seen.list = now;
        for change in changes {
            seen.revision = seen.revision.next();
            self.publisher.publish(seen.revision, change);
        }
        Ok(Snapshot {
            run: self.run,
            revision: seen.revision,
            state: seen.list.clone(),
        })
    }

    /// Looks for whoever follows. What they have stays as it is when the sessions cannot be listed.
    async fn look_for_followers(&self) {
        if let Err(error) = self.look().await {
            tracing::warn!(%error, "the live state of the sessions stays as it was");
        }
    }

    fn looking(&self) -> MutexGuard<'_, Option<JoinHandle<()>>> {
        self.looking.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<C: SessionsContext> FeatureServer for SessionsServer<C> {
    type Feature = Sessions;

    async fn carry_out(&self, operation: SessionsOperation) -> Reply {
        let context = &self.shared.context;
        let reply = match operation {
            SessionsOperation::StartSession(start) => {
                Reply::of::<StartSession>(context.start(start).await)
            }
            SessionsOperation::OpenSession(OpenSession { id }) => {
                Reply::of::<OpenSession>(context.open(id).await)
            }
            SessionsOperation::RenameSession(rename) => {
                Reply::of::<RenameSession>(context.rename(rename).await)
            }
            SessionsOperation::EndSession(EndSession { id }) => {
                Reply::of::<EndSession>(context.end(id).await)
            }
        };
        let is_followed = self.shared.looking().is_some();
        if is_followed {
            self.shared.look_for_followers().await;
        }
        reply
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<SessionList>, SnapshotError> {
        self.shared.look().await.map_err(|error| {
            tracing::error!(%error, "the sessions have no live state to give");
            SnapshotError::Unavailable.into()
        })
    }

    fn publisher(&self) -> &Publisher<SessionListChange> {
        &self.shared.publisher
    }

    fn followers_changed(&self, followers: usize) {
        let mut looking = self.shared.looking();
        if followers == 0 {
            if let Some(task) = looking.take() {
                task.abort();
            }
        } else if looking.is_none() {
            // The first look is that of the snapshot.
            let shared = Arc::downgrade(&self.shared);
            let interval = self.look_every;
            *looking = Some(tokio::spawn(async move {
                loop {
                    tokio::time::sleep(interval).await;
                    let Some(shared) = shared.upgrade() else {
                        return;
                    };
                    shared.look_for_followers().await;
                }
            }));
        }
    }
}
