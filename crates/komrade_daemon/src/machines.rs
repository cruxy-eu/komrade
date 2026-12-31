//! The orchestrator's `Machines` port, in-process over this machine's client.

use std::sync::Arc;

use komrade_machine::prelude::*;
use komrade_machine::{
    Caller, Client, Context, RemoveSessionError, RemoveSessionOpts, StartSessionOpts,
};
use komrade_orchestrator::{MachineError, Machines, Removal, Window};

/// This machine, reached in-process. Session operations wait for git and for
/// the terminals, so each runs off the async runtime.
pub struct LocalMachine<C: Context> {
    client: Arc<Client<C>>,
}

impl<C: Context> Clone for LocalMachine<C> {
    fn clone(&self) -> Self {
        Self::new(Arc::clone(&self.client))
    }
}

impl<C: Context> LocalMachine<C> {
    pub fn new(client: Arc<Client<C>>) -> Self {
        Self { client }
    }
}

impl<C: Context + Send + Sync + 'static> LocalMachine<C> {
    async fn blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Client<C>) -> Result<T, MachineError> + Send + 'static,
    ) -> Result<T, MachineError> {
        let client = Arc::clone(&self.client);
        tokio::task::spawn_blocking(move || f(&client))
            .await
            .or_raise(|| MachineError)?
    }
}

/// `owner`'s live session, if it has one.
fn session_of<C: Context>(
    client: &Client<C>,
    owner: &str,
) -> Result<Option<Session>, MachineError> {
    block_on(client.find_session_by_owner(&owner.into())).or_raise(|| MachineError)
}

/// Runs what the client does with the sessions to its end, on the blocking thread of the call.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Handle::current().block_on(future)
}

impl<C: Context + Send + Sync + 'static> Machines for LocalMachine<C> {
    async fn windows(&self, owner: &str) -> Result<Vec<Window>, MachineError> {
        let owner = owner.to_string();
        self.blocking(move |client| {
            let Some(session) = session_of(client, &owner)? else {
                return Ok(Vec::new());
            };
            let windows = client.session_windows(&session).or_raise(|| MachineError)?;
            Ok(windows.into_iter().map(window).collect())
        })
        .await
    }

    async fn run(
        &self,
        owner: &str,
        title: &str,
        window: &str,
        command: &str,
    ) -> Result<(), MachineError> {
        let (owner, title, window, command) = (
            owner.to_string(),
            title.to_string(),
            window.to_string(),
            command.to_string(),
        );
        self.blocking(move |client| {
            // Start from the repository, as the CLI does from inside it, so
            // the worktree lands next to the repository's own.
            let repo_root = client
                .git()
                .or_raise(|| MachineError)?
                .repo_root()
                .or_raise(|| MachineError)?;
            let opts = StartSessionOpts::default().owner(owner).cwd(repo_root);
            let started = block_on(client.start_session(&title, opts)).or_raise(|| MachineError)?;
            client
                .run_in_session(&started.session, &window, &command)
                .or_raise(|| MachineError)
        })
        .await
    }

    async fn kill(&self, owner: &str, window: &str) -> Result<(), MachineError> {
        let (owner, window) = (owner.to_string(), window.to_string());
        self.blocking(move |client| {
            let session = session_of(client, &owner)?.ok_or_raise(|| MachineError)?;
            client
                .kill_session_window(&session, &window)
                .or_raise(|| MachineError)
        })
        .await
    }

    async fn owners(&self) -> Result<Vec<String>, MachineError> {
        self.blocking(|client| {
            let sessions =
                block_on(client.context().sessions().load()).or_raise(|| MachineError)?;
            Ok(sessions
                .into_iter()
                .filter_map(|s| s.owner)
                .map(String::from)
                .collect())
        })
        .await
    }

    async fn remove(&self, owner: &str) -> Result<Removal, MachineError> {
        let owner = owner.to_string();
        self.blocking(move |client| {
            let Some(session) = session_of(client, &owner)? else {
                return Ok(Removal::Removed);
            };
            let opts = RemoveSessionOpts {
                force: false,
                caller: Caller::Elsewhere,
            };
            match block_on(client.remove_session(session.id.as_str(), opts)) {
                Ok(_) => Ok(Removal::Removed),
                Err(
                    RemoveSessionError::UncommittedChanges
                    | RemoveSessionError::UnpushedCommits
                    | RemoveSessionError::HoldsRepository { .. }
                    | RemoveSessionError::WorktreeShared { .. },
                ) => Ok(Removal::Kept),
                Err(err) => Err(err).or_raise(|| MachineError),
            }
        })
        .await
    }

    async fn orphan(&self, owner: &str) -> Result<(), MachineError> {
        let owner = owner.to_string();
        self.blocking(move |client| {
            if let Some(session) = session_of(client, &owner)? {
                block_on(client.orphan_session(&session)).or_raise(|| MachineError)?;
            }
            Ok(())
        })
        .await
    }

    async fn rename(&self, owner: &str, window: &str, to: &str) -> Result<(), MachineError> {
        let (owner, window, to) = (owner.to_string(), window.to_string(), to.to_string());
        self.blocking(move |client| {
            let session = session_of(client, &owner)?.ok_or_raise(|| MachineError)?;
            client
                .rename_session_window(&session, &window, &to)
                .or_raise(|| MachineError)
        })
        .await
    }
}

fn window(window: PtyWindow) -> Window {
    Window {
        name: window.name,
        state: match window.state {
            WindowState::Running => komrade_orchestrator::WindowState::Running,
            WindowState::Exited(code) => komrade_orchestrator::WindowState::Exited(code),
        },
    }
}
