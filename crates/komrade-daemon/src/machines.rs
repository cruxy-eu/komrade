//! The orchestrator's `Machines` port, in-process over this machine's client.

use std::sync::Arc;

use komrade_machine::prelude::*;
use komrade_machine::{Client, DefaultContext, StartSessionOpts};
use komrade_orchestrator::{MachineError, Machines, Window};

/// This machine, reached in-process. Session operations shell out to git and
/// tmux, so each runs off the async runtime.
#[derive(Clone)]
pub struct LocalMachine {
    client: Arc<Client<DefaultContext>>,
}

impl LocalMachine {
    pub fn new(client: Arc<Client<DefaultContext>>) -> Self {
        Self { client }
    }

    async fn blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Client<DefaultContext>) -> Result<T, MachineError> + Send + 'static,
    ) -> Result<T, MachineError> {
        let client = Arc::clone(&self.client);
        tokio::task::spawn_blocking(move || f(&client))
            .await
            .or_raise(|| MachineError)?
    }
}

/// `owner`'s live session, if it has one.
fn session_of(
    client: &Client<DefaultContext>,
    owner: &str,
) -> Result<Option<Session>, MachineError> {
    client
        .find_session_by_owner(owner)
        .or_raise(|| MachineError)
}

impl Machines for LocalMachine {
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
            let started = client
                .start_session(&title, opts)
                .or_raise(|| MachineError)?;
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
