//! The service that starts a workspace with its first session: it asks the workspaces, and then the sessions.
//!
//! It holds no rule of either and keeps nothing. What may start, and why it did not, those two say.

use std::path::PathBuf;
use std::sync::Arc;

use komrade_control_api::Actor;
use komrade_control_server::{
    FeatureServer, MayFollow, Publisher, Reply, SnapshotError, SnapshotResult,
};
use komrade_kernel::AskedBy;
use komrade_sessions_api::{
    Place, Session, StartSession, StartSessionError, StartSessionWithAgent,
};
use komrade_start_api::{
    Runs, Start, StartOperation, StartWithSessionError, StartWorkspaceWithSession,
    StartedWithSession,
};
use komrade_workspaces_api::StartWorkspace;

use crate::control::Mounted;
use crate::workspaces::ServedSessions;

/// The feature `start`, over the workspaces and the sessions that are `mounted`.
pub(crate) struct StartServer {
    mounted: Arc<Mounted>,
    /// Nothing is ever published on it.
    publisher: Publisher<()>,
}

impl StartServer {
    pub(crate) fn over(mounted: Arc<Mounted>) -> Self {
        Self {
            mounted,
            publisher: Publisher::new(),
        }
    }
}

impl FeatureServer for StartServer {
    type Feature = Start;

    async fn carry_out(&self, actor: Actor, operation: StartOperation) -> Reply {
        let StartOperation::StartWorkspaceWithSession(start) = operation;
        let mounted = Arc::clone(&self.mounted);
        // In a task of its own, because this future ends with the client: the session starts also when nobody waits.
        let started = tokio::spawn(async move { both(&mounted, actor.into(), start).await });
        match started.await {
            Ok(Some(started)) => Reply::of::<StartWorkspaceWithSession>(started),
            Ok(None) | Err(_) => Reply::unavailable(),
        }
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::No
    }

    async fn snapshot(&self) -> SnapshotResult<()> {
        Err(SnapshotError::Unavailable.into())
    }

    fn publisher(&self) -> &Publisher<()> {
        &self.publisher
    }

    fn followers_changed(&self, _: usize) {}
}

/// Makes the workspace, and then starts the session in it. `None` when one of the two does not run. The workspaces may
/// have broken off halfway then, so that does not say that nothing was made.
async fn both(
    mounted: &Mounted,
    asked_by: AskedBy,
    start: StartWorkspaceWithSession,
) -> Option<Result<StartedWithSession, StartWithSessionError>> {
    let workspaces = mounted.workspaces.get()?;
    let sessions = mounted.served_sessions.get()?;
    // That one would start next to the session that is asked for here.
    let workspace = StartWorkspace {
        first_session: None,
        ..start.workspace
    };
    let made = workspaces.start_workspace(asked_by.clone(), workspace);
    let workspace = match made.await? {
        Ok(workspace) => workspace,
        Err(error) => {
            let error = Box::new(error);
            return Some(Err(StartWithSessionError::NotMade { error }));
        }
    };
    let Some(directory) = workspace.directory.clone() else {
        let workspace = Box::new(workspace);
        return Some(Err(StartWithSessionError::NoDirectory { workspace }));
    };
    let place = Place::Workspace {
        workspace: workspace.address.clone(),
    };
    let started = session_in(directory, place, sessions.as_ref(), asked_by, start.runs).await;
    Some(match started {
        Ok(session) => Ok(StartedWithSession { workspace, session }),
        Err(error) => Err(StartWithSessionError::SessionNotStarted {
            workspace: Box::new(workspace),
            error,
        }),
    })
}

async fn session_in(
    directory: PathBuf,
    place: Place,
    sessions: &dyn ServedSessions,
    asked_by: AskedBy,
    runs: Runs,
) -> Result<Session, StartSessionError> {
    let place = Some(place);
    let command = match runs {
        Runs::Shell => None,
        Runs::Command { command } => Some(command),
        Runs::Agent { agent } => {
            let start = StartSessionWithAgent {
                directory,
                place,
                name: None,
                agent,
            };
            return sessions.start_with_agent(asked_by, start).await;
        }
    };
    let start = StartSession {
        directory,
        place,
        name: None,
        prompt: None,
        command,
    };
    sessions.start(asked_by, start).await
}
