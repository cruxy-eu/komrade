//! The sessions of this machine, as the sessions feature of the control plane reaches them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_kernel::{SessionId, WorkspaceAddress};
use komrade_machine::{
    Client, Context, DefaultContext, EndSessionError, OpenMode, OpenSessionError, OpenSessionOpts,
    OpenSessionOutput, RenameSessionError, StartInDirectoryError, StartInDirectoryOpts,
};
use komrade_session::{
    EndSessionError as EndRefusal, OpenSessionError as Refusal, Place,
    RenameSessionError as RenameRefusal, Session, Sessions, TerminalState,
};
use komrade_sessions_api::{self as api, Opened};
use komrade_sessions_server::{
    EndAllError, KeepPlacesError, ListSessionsError, SessionsContext, SessionsSeen, TerminalsSeen,
};
use tokio::sync::Mutex;

/// The sessions of this machine, over `komrade_machine`.
///
/// It opens a session as `komrade session open` does: the terminal that shows tmux switches to it, and
/// `[terminal] focus` brings it to the front.
/// Every call reads the records and tmux again, so what the CLI or the picker did a moment ago counts.
pub struct MachineSessions<C: Context = DefaultContext> {
    client: Arc<Client<C>>,
    /// Held while a session is started, opened, renamed, ended or given its place, so that two requests never hand out
    /// one name.
    changing: Arc<Mutex<()>>,
}

impl<C: Context> MachineSessions<C> {
    pub(crate) fn new(client: Arc<Client<C>>) -> Self {
        Self {
            client,
            changing: Arc::default(),
        }
    }
}

impl<C: Context + Send + Sync + 'static> MachineSessions<C> {
    /// Runs `work` where it may wait for tmux and the disk, or returns why it broke off.
    async fn carry_out<T, F>(
        &self,
        work: impl FnOnce(Arc<Client<C>>) -> F + Send + 'static,
    ) -> Result<T, String>
    where
        T: Send + 'static,
        F: Future<Output = T>,
    {
        let client = Arc::clone(&self.client);
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || runtime.block_on(work(client)))
            .await
            .map_err(|error| {
                tracing::error!(%error, "work on the sessions broke off");
                error.to_string()
            })
    }

    /// Runs `work` while nothing else changes a session. It goes on when whoever asked stops waiting, and nothing else
    /// changes one until it is done.
    async fn change<T, F>(
        &self,
        work: impl FnOnce(Arc<Client<C>>) -> F + Send + 'static,
    ) -> Result<T, String>
    where
        T: Send + 'static,
        F: Future<Output = T>,
    {
        let changing = Arc::clone(&self.changing).lock_owned().await;
        self.carry_out(|client| async move {
            let _changing = changing;
            work(client).await
        })
        .await
    }

    /// The session `id` as the live state has it now, or why it could not be read.
    async fn listed(&self, id: &SessionId) -> Result<Option<api::Session>, String> {
        let list = self.list().await.map_err(|error| error.reason)?;
        Ok(list.sessions.into_iter().find(|session| session.id == *id))
    }
}

impl<C: Context + Send + Sync + 'static> SessionsContext for MachineSessions<C> {
    async fn list(&self) -> Result<SessionsSeen, ListSessionsError> {
        let now = self
            .carry_out(|client| async move { client.sessions_now().await })
            .await
            .map_err(|reason| ListSessionsError { reason })?;
        now.map(|sessions| seen(&sessions))
            .map_err(|error| ListSessionsError {
                reason: error.reason,
            })
    }

    async fn start(
        &self,
        start: api::StartSession,
    ) -> Result<api::Session, api::StartSessionError> {
        let _changing = self.changing.lock().await;
        let opts = StartInDirectoryOpts {
            directory: start.directory,
            place: start.place.map_or(Place::Free, place_from),
            name: start.name,
        };
        let not_started = |reason| api::StartSessionError::NotStarted { reason };
        let started = self
            .carry_out(|client| async move { client.start_in_directory(opts).await })
            .await
            .map_err(not_started)?
            .map_err(|error| match error {
                StartInDirectoryError::DirectoryUnusable { directory, reason } => {
                    api::StartSessionError::DirectoryUnusable { directory, reason }
                }
                other => not_started(other.to_string()),
            })?;
        Ok(listed(&started.sessions, &started.session))
    }

    async fn rename(
        &self,
        rename: api::RenameSession,
    ) -> Result<api::Session, api::RenameSessionError> {
        let _changing = self.changing.lock().await;
        let not_renamed = |reason| api::RenameSessionError::NotRenamed { reason };
        let renamed = self
            .carry_out(|client| async move { client.rename_session(rename.id, rename.name).await })
            .await
            .map_err(not_renamed)?
            .map_err(|error| match error {
                RenameSessionError::Refused {
                    error: RenameRefusal::NotKnown { .. },
                } => api::RenameSessionError::UnknownSession,
                RenameSessionError::Refused {
                    error: RenameRefusal::NameTaken { name, .. },
                } => api::RenameSessionError::NameTaken { name },
                other => not_renamed(other.to_string()),
            })?;
        Ok(listed(&renamed.sessions, &renamed.session))
    }

    async fn end(&self, id: SessionId) -> Result<api::Session, api::EndSessionError> {
        let _changing = self.changing.lock().await;
        let not_ended = |reason| api::EndSessionError::NotEnded { reason };
        let was = self
            .listed(&id)
            .await
            .map_err(not_ended)?
            .ok_or(api::EndSessionError::UnknownSession)?;
        self.carry_out(|client| async move { client.end_session(id).await })
            .await
            .map_err(not_ended)?
            .map_err(|error| match error {
                EndSessionError::Refused {
                    error: EndRefusal::NotKnown { .. },
                } => api::EndSessionError::UnknownSession,
                other => not_ended(other.to_string()),
            })?;
        Ok(was)
    }

    async fn state_places(
        &self,
        places: BTreeMap<PathBuf, api::Place>,
    ) -> Result<(), KeepPlacesError> {
        let places = places_from(places);
        let kept = self.change(|client| async move { client.state_places(places).await });
        kept_as(kept.await)
    }

    async fn enroll(
        &self,
        workspace: WorkspaceAddress,
        directory: &Path,
    ) -> Result<(), KeepPlacesError> {
        let directory = directory.to_path_buf();
        let kept = self.change(|client| async move { client.enroll(workspace, &directory).await });
        kept_as(kept.await)
    }

    async fn keep_places(&self) -> Result<(), KeepPlacesError> {
        let kept = self.change(|client| async move { client.keep_places().await });
        kept_as(kept.await)
    }

    async fn end_all_of(
        &self,
        workspace: WorkspaceAddress,
        places: BTreeMap<PathBuf, api::Place>,
        going: Vec<PathBuf>,
    ) -> Result<(), EndAllError> {
        let places = places_from(places);
        // It goes with this future, when whoever asked stops waiting for it.
        let waiting = Arc::new(());
        let asked = Arc::downgrade(&waiting);
        let is_awaited = move || asked.strong_count() > 0;
        let ended = self
            .change(|client| async move {
                client
                    .end_all_of(workspace, places, going, is_awaited)
                    .await
            })
            .await
            .map_err(|reason| EndAllError { reason })?
            .map_err(|error| EndAllError {
                reason: error.to_string(),
            })?;
        for session in ended {
            tracing::info!(id = %session.id, terminal = %session.terminal(), "a session ended with its workspace");
        }
        Ok(())
    }

    async fn open(&self, id: SessionId) -> Result<Opened, api::OpenSessionError> {
        let _changing = self.changing.lock().await;
        let opts = OpenSessionOpts {
            mode: OpenMode::Switch,
            focus_terminal: true,
        };
        let opened = self
            .carry_out(|client| async move { client.open_session(id.as_str(), opts).await })
            .await;
        match opened {
            Ok(Ok(output)) => Ok(opened_as(&output)),
            Ok(Err(error)) => {
                tracing::info!(?error, "a session was not opened");
                Err(refused_as(&error))
            }
            Err(_) => Err(api::OpenSessionError::NotStarted),
        }
    }
}

/// What `sessions` say of the machine, in the words of the wire.
fn seen(sessions: &Sessions) -> SessionsSeen {
    let mut listed: Vec<api::Session> = sessions
        .records()
        .iter()
        .map(|session| listed(sessions, session))
        .collect();
    listed.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    let terminals = match sessions.found() {
        Some(found) => TerminalsSeen::Listed(
            found
                .into_iter()
                .map(|found| api::Terminal {
                    name: found.terminal.to_string(),
                    place: place_to(found.place),
                    directory: found.directory,
                })
                .collect(),
        ),
        None => TerminalsSeen::NotListed,
    };
    SessionsSeen {
        sessions: listed,
        terminals,
    }
}

fn listed(sessions: &Sessions, session: &Session) -> api::Session {
    api::Session {
        id: session.id.clone(),
        place: place_to(sessions.place_of(session)),
        name: sessions.name_of(session),
        terminal: session.terminal().to_string(),
        state: match sessions.state_of(session) {
            TerminalState::Live => api::TerminalState::Live,
            TerminalState::Down => api::TerminalState::Down,
            TerminalState::Gone => api::TerminalState::Gone,
            TerminalState::Unknown => api::TerminalState::Unknown,
        },
        directory: session.path.clone(),
    }
}

fn place_to(place: Place) -> api::Place {
    match place {
        Place::Workspace { workspace } => api::Place::Workspace { workspace },
        Place::Home { komrade } => api::Place::Home { komrade },
        Place::Free => api::Place::Free,
    }
}

/// How keeping the places went, as the server hears it.
fn kept_as(
    kept: Result<Result<(), komrade_machine::KeepPlacesError>, String>,
) -> Result<(), KeepPlacesError> {
    let kept = kept.map_err(|reason| KeepPlacesError { reason })?;
    kept.map_err(|error| KeepPlacesError {
        reason: error.to_string(),
    })
}

fn places_from(places: BTreeMap<PathBuf, api::Place>) -> BTreeMap<PathBuf, Place> {
    places
        .into_iter()
        .map(|(directory, place)| (directory, place_from(place)))
        .collect()
}

fn place_from(place: api::Place) -> Place {
    match place {
        api::Place::Workspace { workspace } => Place::Workspace { workspace },
        api::Place::Home { komrade } => Place::Home { komrade },
        api::Place::Free => Place::Free,
    }
}

/// What opening a session did, as the wire says it.
fn opened_as(output: &OpenSessionOutput) -> Opened {
    match output {
        OpenSessionOutput::Shown { .. } => Opened::Shown,
        OpenSessionOutput::Restarted { .. } => Opened::Started,
    }
}

/// Why a session was not opened, as the wire says it.
fn refused_as(error: &OpenSessionError) -> api::OpenSessionError {
    match error {
        OpenSessionError::Refused { error } => match error {
            Refusal::Unmatched { .. } => api::OpenSessionError::UnknownSession,
            Refusal::Gone { .. } => api::OpenSessionError::WorktreeGone,
            Refusal::NotRestarted { .. } | Refusal::TerminalsNotListed { .. } => {
                api::OpenSessionError::NotStarted
            }
            Refusal::RestartedNotKept { .. } => api::OpenSessionError::StartedNotKept,
            Refusal::NotShown { .. } => api::OpenSessionError::NoTerminal,
        },
        OpenSessionError::NotLoaded { .. } | OpenSessionError::NotAnswered { .. } => {
            api::OpenSessionError::NotStarted
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use komrade_git::GitoxideBackend;
    use komrade_machine::{
        Config, GitUnavailable, Session, SessionStore, WorktreeManager, WorktreesUnavailable,
    };
    use komrade_pty::MockPtyBackend;
    use komrade_pty::PtyName;
    use komrade_session_files::SessionFiles;

    use super::*;

    const SESSION: &str = "a1b2c3d4";
    const TMUX: &str = "widgets/one";

    /// The sessions of a registry in a directory of the test's own, run as tmux sessions in memory, with no git
    /// and no `[terminal] focus`.
    pub(crate) struct Sessions {
        pub(crate) config: Config,
        pub(crate) registry: SessionFiles,
        pub(crate) pty: MockPtyBackend,
    }

    impl Context for Sessions {
        type Git = GitoxideBackend;
        type Sessions = SessionFiles;
        type Pty = MockPtyBackend;

        fn config(&self) -> &Config {
            &self.config
        }

        fn git(&self) -> komrade_machine::Result<&GitoxideBackend, GitUnavailable> {
            Err(GitUnavailable.into())
        }

        fn sessions(&self) -> &SessionFiles {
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
    async fn machine(dir: &tempfile::TempDir, pty: MockPtyBackend) -> MachineSessions<Sessions> {
        let worktree = dir.path().join("one");
        std::fs::create_dir(&worktree).unwrap();
        let registry = SessionFiles::open(dir.path().join("sessions")).unwrap();
        let session = Session::builder()
            .id(SESSION)
            .path(&worktree)
            .branch("feature/one")
            .prompt("one")
            .created_at(chrono::DateTime::UNIX_EPOCH)
            .terminal(TMUX)
            .build();
        registry.save(&session).await.unwrap();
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

    #[test]
    fn no_session_ends_for_a_workspace_that_nobody_waits_for_any_more() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        runtime.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let worktree = dir.path().join("one");
            let pty = MockPtyBackend::new().with_alive_at(&worktree, TMUX);
            let sessions = machine(&dir, pty).await;
            let workspace: WorkspaceAddress = "widgets/one".parse().unwrap();
            let place = api::Place::Workspace {
                workspace: workspace.clone(),
            };
            // As a tmux that hangs: the one thread that may wait is taken.
            let (recovers, hangs) = std::sync::mpsc::channel::<()>();
            let hanging = tokio::task::spawn_blocking(move || hangs.recv());

            let ending = sessions.end_all_of(workspace, [(worktree, place)].into(), vec![]);
            let ended = tokio::time::timeout(std::time::Duration::from_millis(50), ending).await;
            recovers.send(()).unwrap();
            hanging.await.unwrap().unwrap();
            // It waits for that thread too, so what was asked before is done.
            let seen = sessions.list().await.unwrap();

            assert!(ended.is_err());
            assert_eq!(seen.sessions.len(), 1);
            assert_eq!(seen.sessions[0].state, api::TerminalState::Live);
        });
    }

    #[tokio::test]
    async fn a_session_whose_tmux_session_is_there_is_switched_to() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;

        let opened = sessions.open(SessionId::from(SESSION)).await;

        assert_eq!(opened, Ok(Opened::Shown));
        assert_eq!(switched(&sessions), [PtyName::from(TMUX)]);
    }

    #[tokio::test]
    async fn a_session_whose_tmux_session_is_gone_is_started_again_and_switched_to() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;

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
        let sessions = machine(&dir, MockPtyBackend::new().with_spawn_error(TMUX)).await;

        let unknown = sessions.open(SessionId::from("e5f6a7b8")).await;
        let not_started = sessions.open(SessionId::from(SESSION)).await;

        assert_eq!(unknown, Err(api::OpenSessionError::UnknownSession));
        assert_eq!(not_started, Err(api::OpenSessionError::NotStarted));
        assert!(switched(&sessions).is_empty());
    }

    #[tokio::test]
    async fn a_session_whose_worktree_is_gone_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        std::fs::remove_dir(dir.path().join("one")).unwrap();

        let opened = sessions.open(SessionId::from(SESSION)).await;

        assert_eq!(opened, Err(api::OpenSessionError::WorktreeGone));
    }

    fn name(name: &str) -> api::SessionName {
        api::SessionName::new(name).unwrap()
    }

    #[tokio::test]
    async fn a_session_of_before_is_listed_free_and_called_what_its_tmux_session_is() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;

        let list = sessions.list().await.unwrap();

        assert_eq!(
            list.sessions,
            [api::Session {
                id: SessionId::from(SESSION),
                place: api::Place::Free,
                name: TMUX.to_owned(),
                terminal: TMUX.to_owned(),
                state: api::TerminalState::Live,
                directory: dir.path().join("one"),
            }]
        );
        assert_eq!(list.terminals, TerminalsSeen::Listed(Vec::new()));
    }

    #[tokio::test]
    async fn a_session_is_started_renamed_and_ended_and_its_directory_stays() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let workspace = api::Place::Workspace {
            workspace: api::WorkspaceAddress {
                factory: "komrade".parse().unwrap(),
                folders: Vec::new(),
                name: "one".parse().unwrap(),
            },
        };

        let started = sessions
            .start(api::StartSession {
                directory: dir.path().join("one"),
                place: Some(workspace.clone()),
                name: None,
            })
            .await
            .unwrap();
        let renamed = sessions
            .rename(api::RenameSession {
                id: started.id.clone(),
                name: name("claude"),
            })
            .await
            .unwrap();
        let ended = sessions.end(started.id.clone()).await.unwrap();

        assert_eq!(started.place, workspace);
        assert_eq!(started.terminal, "komrade/one/terminal");
        assert_eq!(started.state, api::TerminalState::Live);
        assert_eq!(renamed.terminal, "komrade/one/claude");
        assert_eq!(ended, renamed);
        assert_eq!(sessions.list().await.unwrap().sessions.len(), 1);
        assert!(dir.path().join("one").is_dir());
    }

    #[tokio::test]
    async fn what_cannot_be_done_is_refused_by_its_case() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive("busy")).await;
        let unknown = || SessionId::from("e5f6a7b8");

        let not_started = sessions
            .start(api::StartSession {
                directory: dir.path().join("gone"),
                place: None,
                name: None,
            })
            .await;
        let taken = sessions
            .rename(api::RenameSession {
                id: SessionId::from(SESSION),
                name: name("busy"),
            })
            .await;
        let not_renamed = sessions
            .rename(api::RenameSession {
                id: unknown(),
                name: name("two"),
            })
            .await;

        assert!(matches!(
            not_started,
            Err(api::StartSessionError::DirectoryUnusable { .. })
        ));
        assert_eq!(
            taken,
            Err(api::RenameSessionError::NameTaken { name: name("busy") })
        );
        assert_eq!(not_renamed, Err(api::RenameSessionError::UnknownSession));
        assert_eq!(
            sessions.end(unknown()).await,
            Err(api::EndSessionError::UnknownSession)
        );
    }
}
