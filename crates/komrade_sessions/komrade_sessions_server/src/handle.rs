//! What the daemon tells the sessions of the workspaces they live in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_sessions_api::{Place, StartSession, WorkspaceAddress};
use tokio::sync::{mpsc, oneshot};

use crate::{EndAllError, SessionsContext, Shared};

/// Tells the sessions what happened to the workspaces, in order. A clone tells the same sessions.
#[derive(Clone)]
pub struct SessionsHandle {
    told: mpsc::UnboundedSender<Told>,
}

/// What the task takes, one at a time.
enum Told {
    Places(BTreeMap<PathBuf, Place>),
    Start(StartSession),
    Ended(WorkspaceAddress),
    Vacate {
        workspace: WorkspaceAddress,
        directory: Option<PathBuf>,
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

    /// Starts the first session of a workspace that was made. One that does not start is logged: I start one myself.
    pub fn start_first(&self, start: StartSession) {
        self.tell(Told::Start(start));
    }

    /// `workspace` is no more, or was archived: ends what was started in it since it was vacated.
    pub fn workspace_ended(&self, workspace: WorkspaceAddress) {
        self.tell(Told::Ended(workspace));
    }

    /// Ends every session of `workspace`, which is at `directory` when it has one, and says when none runs any more:
    /// see [`SessionsContext::end_all_of`]. When this is dropped while others are done first, none is ended.
    ///
    /// # Errors
    ///
    /// [`EndAllError`] when one of them may still run.
    pub async fn vacate(
        &self,
        workspace: &WorkspaceAddress,
        directory: Option<&Path>,
    ) -> Result<(), EndAllError> {
        let (answer, answered) = oneshot::channel();
        self.tell(Told::Vacate {
            workspace: workspace.clone(),
            directory: directory.map(Path::to_path_buf),
            answer,
        });
        answered.await.unwrap_or_else(|_| {
            Err(EndAllError {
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
    let context = &shared.context;
    while let Some(told) = inbox.recv().await {
        match told {
            Told::Places(places) => {
                if let Err(error) = context.state_places(places).await {
                    tracing::warn!(%error, "a session is in its place by its directory alone");
                }
            }
            Told::Start(start) => {
                let place = start.place.clone();
                if let Err(error) = context.start(start).await {
                    tracing::warn!(?place, %error, "the first session of a workspace did not start");
                }
            }
            Told::Ended(workspace) => {
                if let Err(error) = context.end_all_of(workspace.clone(), None).await {
                    tracing::warn!(%workspace, %error, "a session of an ended workspace may still run");
                }
            }
            Told::Vacate {
                workspace,
                directory,
                mut answer,
            } => {
                // Whoever stopped waiting was told that the workspace stays, and asks again.
                let ended = tokio::select! {
                    biased;
                    () = answer.closed() => continue,
                    ended = context.end_all_of(workspace, directory.as_deref()) => ended,
                };
                let _ = answer.send(ended);
            }
        }
        shared.changed().await;
    }
}
