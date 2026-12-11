//! The sessions as a feature of the control plane, inside a daemon.
//!
//! [`SessionsServer`] is the `FeatureServer` that the control plane mounts under `sessions`.
//! It carries out each operation through the [`SessionsContext`] it is handed: the daemon's opens a session with
//! `komrade-machine`, as `komrade session open` does, and `komrade-dev`'s opens nothing.
//! It holds no logic of sessions, and its live state, the fleet view, is not built yet: its snapshot holds nothing,
//! and nothing is ever published.
//!
//! # IO
//!
//! What a context does is its own: this crate awaits it, and the control server does the rest.

use std::sync::Arc;

use komrade_control_api::{Revision, RunId, Snapshot};
use komrade_control_server::{FeatureServer, Publisher, Reply, SnapshotError};
use komrade_kernel::SessionId;
use komrade_sessions_api::{
    Fleet, FleetChange, OpenSession, OpenSessionError, Opened, Sessions, SessionsOperation,
};

/// The sessions of a machine, as the feature reaches them.
pub trait SessionsContext: Send + Sync + 'static {
    /// Shows the session `id` in the terminal that shows tmux, and brings that terminal to the front.
    /// A session whose tmux session is gone is started again in its worktree first.
    ///
    /// # Errors
    ///
    /// The case of [`OpenSessionError`] that kept it from being shown.
    fn open(&self, id: SessionId) -> impl Future<Output = Result<Opened, OpenSessionError>> + Send;
}

/// The sessions on the control plane, over the context `C`. A clone shares its context.
pub struct SessionsServer<C> {
    context: Arc<C>,
    run: RunId,
    publisher: Publisher<FleetChange>,
}

impl<C> Clone for SessionsServer<C> {
    fn clone(&self) -> Self {
        Self {
            context: Arc::clone(&self.context),
            run: self.run,
            publisher: self.publisher.clone(),
        }
    }
}

impl<C: SessionsContext> SessionsServer<C> {
    /// The feature over `context`, in the run `run` of the daemon.
    pub fn new(context: C, run: RunId) -> Self {
        Self {
            context: Arc::new(context),
            run,
            publisher: Publisher::new(),
        }
    }
}

impl<C: SessionsContext> FeatureServer for SessionsServer<C> {
    type Feature = Sessions;

    async fn carry_out(&self, operation: SessionsOperation) -> Reply {
        match operation {
            SessionsOperation::OpenSession(OpenSession { id }) => {
                Reply::of::<OpenSession>(self.context.open(id).await)
            }
        }
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<Fleet>, SnapshotError> {
        Ok(Snapshot {
            run: self.run,
            revision: Revision::INITIAL,
            state: Fleet::default(),
        })
    }

    fn publisher(&self) -> &Publisher<FleetChange> {
        &self.publisher
    }

    fn followers_changed(&self, _: usize) {}
}
