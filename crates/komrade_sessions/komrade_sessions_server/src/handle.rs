//! What the daemon tells the sessions of the workspaces they live in.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use komrade_kernel::{AskedBy, SessionId};
use komrade_sessions_api::{Caller, Place, StartSession, WorkspaceAddress};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;

use crate::{EndAllError, KeepPlacesError, SessionsContext, Shared, WhileWorking};

/// How long after a place could not be kept that is tried again: until it is, ever longer apart, up to a minute.
const KEEP_AGAIN: ExponentialBuilder = ExponentialBuilder::new()
    .with_min_delay(Duration::from_millis(250))
    .with_max_delay(Duration::from_mins(1))
    .without_max_times();

/// Tells the sessions what happened to the workspaces, in order. A clone tells the same sessions.
#[derive(Clone)]
pub struct SessionsHandle {
    told: mpsc::UnboundedSender<Told>,
}

/// What the task takes, one at a time.
enum Told {
    Places(BTreeMap<PathBuf, Place>),
    Start {
        asked_by: AskedBy,
        start: StartSession,
    },
    Ended(WorkspaceAddress),
    DirectoryGone(PathBuf),
    Enroll {
        workspace: WorkspaceAddress,
        directory: PathBuf,
        answer: oneshot::Sender<Result<(), KeepPlacesError>>,
    },
    Vacate {
        asked_by: AskedBy,
        workspace: WorkspaceAddress,
        places: BTreeMap<PathBuf, Place>,
        going: Vec<PathBuf>,
        agreed: BTreeSet<SessionId>,
        caller: Option<Caller>,
        answer: oneshot::Sender<Result<(), EndAllError>>,
    },
}

impl SessionsHandle {
    pub(crate) fn over<C: SessionsContext>(shared: Arc<Shared<C>>) -> Self {
        let (told, inbox) = mpsc::unbounded_channel();
        tokio::spawn(take(shared, inbox));
        Self { told }
    }

    /// Whose each directory is now, whole: see [`SessionsContext::state_places`].
    pub fn state_places(&self, places: BTreeMap<PathBuf, Place>) {
        self.tell(Told::Places(places));
    }

    /// Starts the first session of a workspace that was made, as `asked_by` whoever asked for that. One that does not
    /// start is logged: I start one myself.
    pub fn start_first(&self, asked_by: AskedBy, start: StartSession) {
        self.tell(Told::Start { asked_by, start });
    }

    /// `workspace` is no more, or was archived: ends what was started in it since it was vacated.
    pub fn workspace_ended(&self, workspace: WorkspaceAddress) {
        self.tell(Told::Ended(workspace));
    }

    /// `directory` was removed, and was no workspace's: ends the shells that komrade started there, see
    /// [`SessionsContext::end_shells`].
    pub fn directory_gone(&self, directory: PathBuf) {
        self.tell(Told::DirectoryGone(directory));
    }

    /// `directory` is `workspace` from now on, and so are the sessions there: says when that is kept, see
    /// [`SessionsContext::enroll`]. It is done also when this is dropped, and tried again when it fails.
    ///
    /// # Errors
    ///
    /// [`KeepPlacesError`] when it was not kept yet.
    pub async fn enroll(
        &self,
        workspace: &WorkspaceAddress,
        directory: &Path,
    ) -> Result<(), KeepPlacesError> {
        let (answer, answered) = oneshot::channel();
        self.tell(Told::Enroll {
            workspace: workspace.clone(),
            directory: directory.to_path_buf(),
            answer,
        });
        answered.await.unwrap_or_else(|_| {
            Err(KeepPlacesError {
                reason: "the sessions do not run".to_owned(),
            })
        })
    }

    /// Ends every session of `workspace`, the one that `caller` is in last, and says when none runs any more. Those that
    /// were `agreed` to end also while their agents work: see [`SessionsContext::end_all_of`]. When this is dropped while others are done first, none is ended.
    ///
    /// # Errors
    ///
    /// [`EndAllError`] when one of them may still run.
    pub async fn vacate(
        &self,
        asked_by: AskedBy,
        workspace: &WorkspaceAddress,
        places: BTreeMap<PathBuf, Place>,
        going: Vec<PathBuf>,
        agreed: BTreeSet<SessionId>,
        caller: Option<Caller>,
    ) -> Result<(), EndAllError> {
        let (answer, answered) = oneshot::channel();
        self.tell(Told::Vacate {
            asked_by,
            workspace: workspace.clone(),
            places,
            going,
            agreed,
            caller,
            answer,
        });
        // The task that ends them broke off, so how far it came is not known.
        answered.await.unwrap_or_else(|_| {
            Err(EndAllError::NotAllEnded {
                reason: "the sessions do not run".to_owned(),
            })
        })
    }

    fn tell(&self, told: Told) {
        if self.told.send(told).is_err() {
            tracing::error!("the sessions do not hear of the workspaces any more");
        }
    }
}

/// Takes what the sessions are told until nobody tells them anything any more.
async fn take<C: SessionsContext>(
    shared: Arc<Shared<C>>,
    mut inbox: mpsc::UnboundedReceiver<Told>,
) {
    let _closing = shared.publisher.close_on_panic();
    let context = &shared.context;
    let mut keeping_again = JoinSet::new();
    while let Some(told) = inbox.recv().await {
        match told {
            Told::Places(places) => {
                if let Err(error) = context.state_places(places).await {
                    tracing::warn!(%error, "a session is in its place by its directory alone");
                    keep_again(&mut keeping_again, &shared);
                }
            }
            Told::Enroll {
                workspace,
                directory,
                answer,
            } => {
                let enrolled = context.enroll(workspace, &directory).await;
                if enrolled.is_err() {
                    keep_again(&mut keeping_again, &shared);
                }
                // Whoever stopped waiting was told that it may not be kept.
                let _ = answer.send(enrolled);
            }
            Told::Start { asked_by, start } => {
                let place = start.place.clone();
                if let Err(error) = context.start(asked_by, start).await {
                    tracing::warn!(?place, %error, "the first session of a workspace did not start");
                }
            }
            Told::Ended(workspace) => {
                // Whoever ended the workspace did not know of them.
                let ending = context.end_all_of(
                    AskedBy::Nobody,
                    workspace.clone(),
                    BTreeMap::new(),
                    Vec::new(),
                    WhileWorking::Each,
                    None,
                );
                if let Err(error) = ending.await {
                    tracing::warn!(%workspace, %error, "a session of an ended workspace may still run");
                }
            }
            Told::DirectoryGone(directory) => {
                if let Err(error) = context.end_shells(directory.clone()).await {
                    let directory = directory.display();
                    tracing::warn!(%directory, %error, "a shell in a directory that is gone may still run");
                }
            }
            Told::Vacate {
                asked_by,
                workspace,
                places,
                going,
                agreed,
                caller,
                mut answer,
            } => {
                // Whoever stopped waiting was told that the workspace stays, and asks again.
                let agreed = WhileWorking::Named(agreed);
                let ended = tokio::select! {
                    biased;
                    () = answer.closed() => continue,
                    ended = context.end_all_of(asked_by, workspace, places, going, agreed, caller) => ended,
                };
                let _ = answer.send(ended);
            }
        }
        shared.changed().await;
    }
}

/// Tries to keep the places of the sessions until each is kept, in place of what `keeping` tries.
fn keep_again<C: SessionsContext>(keeping: &mut JoinSet<()>, shared: &Arc<Shared<C>>) {
    let shared = Arc::clone(shared);
    *keeping = JoinSet::new();
    keeping.spawn(async move {
        let kept = (|| shared.context.keep_places())
            .retry(KEEP_AGAIN)
            .notify(|error, wait| tracing::debug!(%error, ?wait, "the places are kept later"))
            .await;
        if kept.is_ok() {
            shared.changed().await;
        }
    });
}
