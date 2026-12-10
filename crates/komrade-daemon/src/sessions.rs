//! The sessions of this machine, as the sessions feature of the control plane reaches them.

use std::sync::Arc;

use komrade_kernel::SessionId;
use komrade_machine::{
    Client, Context, DefaultContext, OpenMode, OpenSessionError, OpenSessionOpts, OpenSessionOutput,
};
use komrade_sessions_api::{self as api, Opened};
use komrade_sessions_server::SessionsContext;

/// The sessions of this machine, opened through `komrade-machine` as `komrade session open` and the console open
/// them: the terminal that shows tmux switches to the session, and `[terminal] focus` brings it to the front.
pub struct MachineSessions<C: Context = DefaultContext> {
    client: Arc<Client<C>>,
}

impl<C: Context> MachineSessions<C> {
    pub(crate) fn new(client: Arc<Client<C>>) -> Self {
        Self { client }
    }
}

impl<C: Context + Send + Sync + 'static> SessionsContext for MachineSessions<C> {
    async fn open(&self, id: SessionId) -> Result<Opened, api::OpenSessionError> {
        let client = Arc::clone(&self.client);
        // Opening runs tmux and the focus command, and waits for both.
        let opened = tokio::task::spawn_blocking(move || {
            let opts = OpenSessionOpts {
                mode: OpenMode::Switch,
                focus_terminal: true,
            };
            client.open_session(id.as_str(), opts)
        })
        .await;
        match opened {
            Ok(Ok(output)) => Ok(opened_as(&output)),
            Ok(Err(error)) => {
                tracing::info!(?error, "a session was not opened");
                Err(refused_as(&error))
            }
            Err(error) => {
                tracing::error!(%error, "opening a session ended before it said how");
                Err(api::OpenSessionError::NotStarted)
            }
        }
    }
}

/// What opening a session did, as the wire says it.
fn opened_as(output: &OpenSessionOutput) -> Opened {
    if output.restarted {
        Opened::Started
    } else {
        Opened::Shown
    }
}

/// Why a session was not opened, as the wire says it.
fn refused_as(error: &OpenSessionError) -> api::OpenSessionError {
    match error {
        OpenSessionError::NotFound(_) | OpenSessionError::Ambiguous(..) => {
            api::OpenSessionError::UnknownSession
        }
        OpenSessionError::Stale(_) => api::OpenSessionError::WorktreeGone,
        OpenSessionError::PtyUnavailable | OpenSessionError::RespawnPtyFailed => {
            api::OpenSessionError::NotStarted
        }
        OpenSessionError::SwitchFailed | OpenSessionError::AttachFailed => {
            api::OpenSessionError::NoTerminal
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_git::GitoxideBackend;
    use komrade_machine::{
        Config, GitUnavailable, Registry, Session, SessionStore, WorktreeManager,
        WorktreesUnavailable,
    };
    use komrade_pty::MockPtyBackend;
    use komrade_pty::PtyName;

    use super::*;

    const SESSION: &str = "a1b2c3d4";
    const TMUX: &str = "widgets/one";

    /// The sessions of a registry in a directory of the test's own, run as tmux sessions in memory, with no git
    /// and no `[terminal] focus`.
    struct Sessions {
        config: Config,
        registry: Registry,
        pty: MockPtyBackend,
    }

    impl Context for Sessions {
        type Git = GitoxideBackend;
        type Sessions = Registry;
        type Pty = MockPtyBackend;

        fn config(&self) -> &Config {
            &self.config
        }

        fn git(&self) -> komrade_machine::Result<&GitoxideBackend, GitUnavailable> {
            Err(GitUnavailable.into())
        }

        fn sessions(&self) -> &Registry {
            &self.registry
        }

        fn pty(&self) -> Option<&MockPtyBackend> {
            Some(&self.pty)
        }

        fn worktrees(
            &self,
        ) -> komrade_machine::Result<WorktreeManager<'_, &GitoxideBackend>, WorktreesUnavailable>
        {
            Err(WorktreesUnavailable.into())
        }
    }

    /// The session [`SESSION`] in its worktree in `dir`, whose tmux session is [`TMUX`], alive when `pty` says so.
    fn machine(dir: &tempfile::TempDir, pty: MockPtyBackend) -> MachineSessions<Sessions> {
        let worktree = dir.path().join("one");
        std::fs::create_dir(&worktree).unwrap();
        let registry = Registry::with_path(dir.path().join("sessions")).unwrap();
        let session = Session::builder()
            .id(SESSION)
            .path(&worktree)
            .branch("feature/one")
            .prompt("one")
            .pty_name(TMUX)
            .build();
        registry.save(&session).unwrap();
        let context = Sessions {
            config: Config::default(),
            registry,
            pty,
        };
        MachineSessions::new(Arc::new(Client::new(context)))
    }

    /// The tmux sessions that a terminal was switched to.
    fn switched(sessions: &MachineSessions<Sessions>) -> Vec<PtyName> {
        sessions.client.pty().unwrap().switches()
    }

    #[tokio::test]
    async fn a_session_whose_tmux_session_is_there_is_switched_to() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX));

        let opened = sessions.open(SessionId::from(SESSION)).await;

        assert_eq!(opened, Ok(Opened::Shown));
        assert_eq!(switched(&sessions), [PtyName::from(TMUX)]);
    }

    #[tokio::test]
    async fn a_session_whose_tmux_session_is_gone_is_started_again_and_switched_to() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new());

        let opened = sessions.open(SessionId::from(SESSION)).await;

        assert_eq!(opened, Ok(Opened::Started));
        assert_eq!(
            sessions.client.pty().unwrap().spawns(),
            [PtyName::from(TMUX)]
        );
        assert_eq!(switched(&sessions), [PtyName::from(TMUX)]);
    }

    #[tokio::test]
    async fn a_session_that_nobody_knows_or_whose_tmux_session_does_not_start_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_spawn_error(TMUX));

        let unknown = sessions.open(SessionId::from("e5f6a7b8")).await;
        let not_started = sessions.open(SessionId::from(SESSION)).await;

        assert_eq!(unknown, Err(api::OpenSessionError::UnknownSession));
        assert_eq!(not_started, Err(api::OpenSessionError::NotStarted));
        assert!(switched(&sessions).is_empty());
    }

    #[tokio::test]
    async fn a_session_whose_worktree_is_gone_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX));
        std::fs::remove_dir(dir.path().join("one")).unwrap();

        let opened = sessions.open(SessionId::from(SESSION)).await;

        assert_eq!(opened, Err(api::OpenSessionError::WorktreeGone));
    }
}
