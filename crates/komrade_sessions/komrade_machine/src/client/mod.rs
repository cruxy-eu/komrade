use crate::config::Config;
use crate::prelude::*;
use crate::worktree::WorktreeManager;
use komrade_dirs::KomradeDirs;
use komrade_git::{GitBackend, GitoxideBackend};
use komrade_pty::PtyBackend;
use komrade_session::SessionStore;
use komrade_session_files::SessionFiles;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

mod run;

pub use komrade_session::{Caller, Lobby};

mod remove;
pub use remove::{
    RemoveSessionError, RemoveSessionInfo, RemoveSessionOpts, RemoveSessionOutput, SessionInfo,
};

mod stop;
pub use stop::{AtRisk, StopSessionError, StopSessionOpts, StopSessionOutput, WhenWorkWouldBeLost};

mod remove_worktree;
pub use remove_worktree::{RemoveWorktreeError, RemoveWorktreeOpts};

mod remove_clone;
pub use remove_clone::RemoveCloneError;

mod prune;
pub use prune::{PruneSessionsError, PruneSessionsOpts, PruneSessionsOutput};

mod start;
pub use start::{StartSessionError, StartSessionOpts, StartSessionOutput};

mod handed;
use handed::Places;
pub use handed::{
    ChangedSession, EndAllError, EndSessionError, KeepPlacesError, RenameSessionError,
    StartInDirectoryError, StartInDirectoryOpts,
};

mod open;
pub use open::{OpenMode, OpenSessionError, OpenSessionOpts, OpenSessionOutput};

mod terminal;
pub use terminal::{OpenShellError, OpenTerminalError, RunningSession, ShowIn};

mod list;
pub use list::{ListSessionsError, ListSessionsOpts, ListSessionsOutput, SessionEntry};

mod windows;
pub use windows::SessionWindowError;

mod orphan;
pub use orphan::OrphanSessionError;

use komrade_tmux::{TmuxContext, TmuxPtyBackend};

/// Asks whether to remove a session.
type SessionConfirmFn = Box<dyn FnOnce(&RemoveSessionInfo) -> bool + Send>;
/// Asks whether to forget sessions.
type SessionsConfirmFn = Box<dyn FnOnce(&[Session]) -> bool + Send>;

#[derive(thiserror::Error, Debug)]
pub enum ClientError {
    #[error("Failed to load configuration")]
    ConfigFailed,
    #[error("Failed to open git repository")]
    GitFailed,
    #[error("Failed to initialize session store")]
    SessionStoreFailed,
}

/// Core context providing access to config, git, sessions, and PTYs.
pub trait Context {
    type Git: GitBackend;
    type Sessions: SessionStore;
    type Pty: PtyBackend;

    fn config(&self) -> &Config;
    fn git(&self) -> Result<&Self::Git, GitUnavailable>;
    fn sessions(&self) -> &Self::Sessions;
    fn pty(&self) -> Option<&Self::Pty>;
    fn worktrees(&self) -> Result<WorktreeManager<'_, &Self::Git>, WorktreesUnavailable>;
}

#[derive(thiserror::Error, Debug)]
#[error("Git repository not available")]
pub struct GitUnavailable;
#[derive(thiserror::Error, Debug)]
#[error("tmux not available")]
pub struct TmuxUnavailable;
#[derive(thiserror::Error, Debug)]
#[error("sessions not available")]
pub struct SessionsUnavailable;
#[derive(thiserror::Error, Debug)]
#[error("worktrees not available")]
pub struct WorktreesUnavailable;

/// Default context: real git, the records of the sessions in files, and
/// their terminals as tmux sessions on the default tmux server.
pub struct DefaultContext {
    config: Config,
    git: Option<GitoxideBackend>,
    sessions: SessionFiles,
    pty: Option<TmuxPtyBackend<TmuxContext>>,
}

impl DefaultContext {
    pub fn new(config: Config, dirs: &KomradeDirs) -> Result<Self, ClientError> {
        let git = GitoxideBackend::open(None, config.git.options.clone()).ok();
        Self::with_git(config, dirs, git)
    }

    /// Like [`Self::new`], with git opened at `worktree` instead of discovered
    /// from the current directory.
    pub fn in_worktree(
        config: Config,
        dirs: &KomradeDirs,
        worktree: &std::path::Path,
    ) -> Result<Self, ClientError> {
        let git =
            GitoxideBackend::open(Some(&worktree.to_path_buf()), config.git.options.clone()).ok();
        Self::with_git(config, dirs, git)
    }

    fn with_git(
        config: Config,
        dirs: &KomradeDirs,
        git: Option<GitoxideBackend>,
    ) -> Result<Self, ClientError> {
        let sessions =
            SessionFiles::open(dirs.sessions()).or_raise(|| ClientError::SessionStoreFailed)?;
        let tmux = Arc::new(TmuxContext::new(config.tmux.clone()));
        let pty = Some(TmuxPtyBackend::new(tmux));

        Ok(DefaultContext {
            config,
            git,
            sessions,
            pty,
        })
    }
}

impl Context for DefaultContext {
    type Git = GitoxideBackend;
    type Sessions = SessionFiles;
    type Pty = TmuxPtyBackend<TmuxContext>;

    fn config(&self) -> &Config {
        &self.config
    }

    fn git(&self) -> Result<&GitoxideBackend, GitUnavailable> {
        self.git.as_ref().ok_or(GitUnavailable.into())
    }

    fn sessions(&self) -> &SessionFiles {
        &self.sessions
    }

    fn pty(&self) -> Option<&TmuxPtyBackend<TmuxContext>> {
        self.pty.as_ref()
    }

    fn worktrees(&self) -> Result<WorktreeManager<'_, &GitoxideBackend>, WorktreesUnavailable> {
        let git = self.git().or_raise(|| WorktreesUnavailable)?;
        Ok(WorktreeManager::new(
            git,
            &self.config.worktree,
            &self.config.branch,
            self.config.config_dir.as_deref(),
        ))
    }
}

/// The komrade client.
pub struct Client<C: Context> {
    context: C,
    /// Whose each directory is, as was stated last. Nobody states it to the CLI.
    places: RwLock<Places>,
}

impl<C: Context> Client<C> {
    pub fn with_context(context: C) -> Self {
        Client {
            context,
            places: RwLock::default(),
        }
    }
}

impl Client<DefaultContext> {
    /// Create a client from config, keeping sessions in `dirs`.
    pub fn from_config(config: Config, dirs: &KomradeDirs) -> Result<Self, ClientError> {
        let context = DefaultContext::new(config, dirs)?;
        Ok(Client::with_context(context))
    }

    /// Create a client for the repository containing `worktree`.
    pub fn from_config_in(
        config: Config,
        dirs: &KomradeDirs,
        worktree: &std::path::Path,
    ) -> Result<Self, ClientError> {
        let context = DefaultContext::in_worktree(config, dirs, worktree)?;
        Ok(Client::with_context(context))
    }
}

impl<C: Context> Client<C> {
    /// Create a client with an explicit [`Context`].
    ///
    /// This is the primary way to construct a `Client` in tests or when you need
    /// full control over the backing implementations (git, sessions, PTYs).
    ///
    /// For production use, prefer [`Client::from_config`] on `Client<DefaultContext>`,
    /// which auto-discovers the git repo and runs sessions on the default tmux server.
    pub fn new(context: C) -> Self {
        Client::with_context(context)
    }

    /// Access the underlying context.
    pub fn context(&self) -> &C {
        &self.context
    }

    /// Access the PTY backend, if available.
    pub fn pty(&self) -> Option<&C::Pty> {
        self.context.pty()
    }

    /// Access the client configuration.
    pub fn config(&self) -> &Config {
        self.context.config()
    }

    /// Access the git backend, if available.
    pub fn git(&self) -> Result<&C::Git, GitUnavailable> {
        self.context.git()
    }

    /// Start a new session.
    ///
    /// 1. **Owner** — When `opts.owner` names a session whose directory is
    ///    there, that session is returned, and nothing is made.
    /// 2. **Branch and worktree** — Derives a branch name from the `prompt`
    ///    (or uses `opts.branch`) and creates its worktree. Git's part, which
    ///    goes with the old factory in step D6.
    /// 3. **Session** — The sessions keep it, start its terminal, named after
    ///    the worktree (with a number when that name is taken), and switch the
    ///    client to it when `opts.switch` asks.
    pub async fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> std::result::Result<StartSessionOutput, StartSessionError> {
        start::start_session(&self.context, prompt, opts).await
    }

    /// Takes whose each directory is, whole: the workspaces of this machine, and the worktrees in them that are none
    /// of theirs. Each session that is in a workspace by its directory alone keeps that as its place, also for a
    /// process that nobody states anything to.
    pub async fn state_places(
        &self,
        places: std::collections::BTreeMap<PathBuf, komrade_session::Place>,
    ) -> std::result::Result<(), KeepPlacesError> {
        let places = handed::resolved(places);
        *self.places.write().unwrap_or_else(PoisonError::into_inner) = places.clone();
        handed::keep_places(&self.context, places).await
    }

    /// Tries again to keep the place of each session that is in one by its directory alone, as it was stated last.
    pub async fn keep_places(&self) -> std::result::Result<(), KeepPlacesError> {
        handed::keep_places(&self.context, self.places()).await
    }

    /// Takes that `directory` is `workspace` from now on, next to what was stated before, and keeps that as the place
    /// of the sessions there. It fails when one of those did not keep it, and not for another one.
    pub async fn enroll(
        &self,
        workspace: komrade_session::WorkspaceAddress,
        directory: &Path,
    ) -> std::result::Result<(), KeepPlacesError> {
        let place = komrade_session::Place::Workspace { workspace };
        let stated = handed::resolved(Places::from([(directory.into(), place.clone())]));
        let places = {
            let mut places = self.places.write().unwrap_or_else(PoisonError::into_inner);
            places.extend(stated);
            places.clone()
        };
        match handed::keep_places(&self.context, places).await {
            Err(KeepPlacesError::Refused {
                error: komrade_session::KeepPlacesError::NotSaved { sessions },
            }) if sessions.iter().all(|it| it.session.place != place) => Ok(()),
            kept => kept,
        }
    }

    fn places(&self) -> Places {
        self.places
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// End every session of `workspace`, and what runs in them. The first that does not end stops it, and none ends
    /// while another session is in one of the directories `going`, which go next. This removes none of them, and a
    /// terminal that I started there by hand goes on.
    ///
    /// `places` says whose each directory of the workspace is now, and counts over what was stated before. Once
    /// `is_awaited` says that nobody waits any more, no further session is ended. The session that `caller` is in ends
    /// last, and its clients go to the lobby first.
    pub async fn end_all_of(
        &self,
        workspace: komrade_session::WorkspaceAddress,
        places: std::collections::BTreeMap<PathBuf, komrade_session::Place>,
        going: Vec<PathBuf>,
        caller: Caller,
        is_awaited: impl Fn() -> bool + Send + Sync,
    ) -> std::result::Result<Vec<Session>, EndAllError> {
        let mut known = self.places();
        known.extend(handed::resolved(places));
        let going = handed::resolved_too(going);
        handed::end_all_of(&self.context, known, workspace, going, caller, is_awaited).await
    }

    /// The sessions of this machine as they are now, with what tmux and the disk say of them: what is kept is read
    /// again, so what another process did is in it.
    pub async fn sessions_now(
        &self,
    ) -> std::result::Result<komrade_session::Sessions, komrade_session::SessionStoreError> {
        handed::sessions_now(&self.context, self.places()).await
    }

    /// Start a session in a directory that is there, with my shell in it. No worktree is made, and nothing shows it.
    pub async fn start_in_directory(
        &self,
        opts: StartInDirectoryOpts,
    ) -> std::result::Result<ChangedSession, StartInDirectoryError> {
        handed::start(&self.context, self.places(), opts).await
    }

    /// Give a session another name in its place, and its terminal the name that follows, also while it runs.
    pub async fn rename_session(
        &self,
        id: komrade_session::SessionId,
        name: komrade_session::SessionName,
    ) -> std::result::Result<ChangedSession, RenameSessionError> {
        handed::rename(&self.context, self.places(), id, name).await
    }

    /// End a session and what runs in it. Its directory stays, also when it is a worktree that was made for it:
    /// [`remove_session`](Self::remove_session) removes that one too. When `caller` is in it, its clients go to the
    /// lobby first.
    pub async fn end_session(
        &self,
        id: komrade_session::SessionId,
        caller: Caller,
    ) -> std::result::Result<Session, EndSessionError> {
        handed::end(&self.context, id, caller).await
    }

    /// Start the terminal of the session `id` again when it is down. Nothing shows it.
    pub async fn start_terminal(
        &self,
        id: komrade_session::SessionId,
    ) -> std::result::Result<RunningSession, OpenSessionError> {
        terminal::start_terminal(&self.context, self.places(), id).await
    }

    /// Show the session `id`, starting its terminal again first when it is down.
    pub async fn show_session(
        &self,
        id: komrade_session::SessionId,
        show_in: ShowIn,
    ) -> std::result::Result<RunningSession, OpenSessionError> {
        terminal::show_session(&self.context, self.places(), id, show_in).await
    }

    /// Show the terminal that is called `name`, whoever started it.
    pub async fn show_terminal(
        &self,
        name: komrade_session::TerminalName,
        show_in: ShowIn,
    ) -> std::result::Result<(), OpenTerminalError> {
        terminal::show_terminal(&self.context, name, show_in).await
    }

    /// My shell in `directory` that is no session, started when there is none. Nothing shows it.
    pub async fn start_shell(
        &self,
        directory: PathBuf,
    ) -> std::result::Result<komrade_session::OpenedShell, OpenShellError> {
        terminal::start_shell(&self.context, directory).await
    }

    /// Show my shell in `directory` that is no session, starting one first when there is none.
    pub async fn show_shell(
        &self,
        directory: PathBuf,
        show_in: ShowIn,
    ) -> std::result::Result<komrade_session::OpenedShell, OpenShellError> {
        terminal::show_shell(&self.context, directory, show_in).await
    }

    /// What is on the screen of the terminal that is called `name`, whoever started it.
    pub async fn read_terminal(
        &self,
        name: &komrade_session::TerminalName,
    ) -> std::result::Result<String, komrade_session::ReadTerminalError> {
        terminal::read_terminal(&self.context, name).await
    }

    /// List the sessions, the newest first, with their status checks.
    pub async fn list_sessions(
        &self,
        opts: ListSessionsOpts,
    ) -> std::result::Result<Vec<SessionEntry>, ListSessionsError> {
        list::list_sessions(&self.context, opts).await
    }

    /// Open the one session that `query` matches (its ID or the start of it,
    /// its directory, its branch, or words of its prompt; see
    /// [`SessionMatch`]), starting its terminal again when it is down, and
    /// switch the client to it or attach this terminal, per
    /// [`OpenSessionOpts::mode`].
    pub async fn open_session(
        &self,
        query: &str,
        opts: OpenSessionOpts,
    ) -> std::result::Result<OpenSessionOutput, OpenSessionError> {
        open::open_session(&self.context, self.places(), query, opts).await
    }

    /// The session started with `owner` (see [`StartSessionOpts::owner`])
    /// whose directory is there, if any.
    pub async fn find_session_by_owner(
        &self,
        owner: &komrade_session::Owner,
    ) -> std::result::Result<Option<Session>, StartSessionError> {
        start::find_by_owner(&self.context, owner).await
    }

    /// The windows of `session`, each running or finished; empty if its tmux
    /// session is gone.
    pub fn session_windows(
        &self,
        session: &Session,
    ) -> std::result::Result<Vec<komrade_pty::PtyWindow>, SessionWindowError> {
        windows::windows(&self.context, session)
    }

    /// Run `cmd` in a new window called `window` of `session`, in its worktree.
    /// The window keeps its output and exit status after the command ends.
    pub fn run_in_session(
        &self,
        session: &Session,
        window: &str,
        cmd: &str,
    ) -> std::result::Result<(), SessionWindowError> {
        windows::run(&self.context, session, window, cmd)
    }

    /// Kill the window called `window` of `session`.
    pub fn kill_session_window(
        &self,
        session: &Session,
        window: &str,
    ) -> std::result::Result<(), SessionWindowError> {
        windows::kill(&self.context, session, window)
    }

    /// Rename the window called `window` of `session` to `to`.
    pub fn rename_session_window(
        &self,
        session: &Session,
        window: &str,
        to: &str,
    ) -> std::result::Result<(), SessionWindowError> {
        windows::rename(&self.context, session, window, to)
    }

    /// Orphan `session`: clear its owner, so it lives on as a plain session
    /// that its former owner no longer manages. It keeps running.
    pub async fn orphan_session(
        &self,
        session: &Session,
    ) -> std::result::Result<Session, OrphanSessionError> {
        orphan::orphan(&self.context, session).await
    }

    /// Forget the sessions whose directory is gone, and end their terminals.
    ///
    /// `opts.dry_run` only says which; `opts.confirm` is asked first, with
    /// them.
    pub async fn prune_sessions(
        &self,
        opts: PruneSessionsOpts,
    ) -> std::result::Result<PruneSessionsOutput, PruneSessionsError> {
        prune::prune_sessions(&self.context, opts).await
    }

    /// Forget those of `seen` whose directory is gone still, and end their terminals.
    pub async fn forget_gone(
        &self,
        seen: &[SessionId],
    ) -> std::result::Result<Vec<Session>, PruneSessionsError> {
        prune::forget_gone(&self.context, seen).await
    }

    /// The one session that `query` matches, as
    /// [`remove_session`](Self::remove_session) finds it.
    pub async fn find_session(
        &self,
        query: &str,
    ) -> std::result::Result<Session, RemoveSessionError> {
        remove::find_session(&self.context, self.places(), query).await
    }

    /// Remove the one session that `query` matches (as
    /// [`open_session`](Self::open_session) matches):
    ///
    /// 1. **Confirmation** — `opts.confirm`, when given, is asked first.
    /// 2. **Safety checks** — Unless `opts.force`, refuses when its worktree has
    ///    uncommitted changes or unpushed commits.
    /// 3. **Worktree** — Removes it. Skipped when its directory is gone, and for a session that was handed its
    ///    directory, or whose worktree was adopted as a workspace: that stays and is not checked.
    /// 4. **Session** — The sessions forget it, and end its terminal last,
    ///    sending the caller to the lobby first when they are in it.
    pub async fn remove_session(
        &self,
        query: &str,
        opts: RemoveSessionOpts,
    ) -> std::result::Result<RemoveSessionOutput, RemoveSessionError> {
        remove::remove_session(&self.context, self.places(), query, opts).await
    }

    /// The komrade session the caller is in; what [`Self::stop_session`]
    /// stops. Its worktree is where git should be opened to stop it.
    pub async fn session_of(
        &self,
        caller: &Caller,
    ) -> std::result::Result<Session, StopSessionError> {
        stop::session_of(&self.context, self.places(), caller).await
    }

    /// Remove the session the caller is in, and send them to the lobby.
    pub async fn stop_session(
        &self,
        opts: StopSessionOpts,
    ) -> std::result::Result<StopSessionOutput, StopSessionError> {
        stop::stop_session(&self.context, self.places(), opts).await
    }

    /// Bring the local `branch` of this repository up to its remote: pulled
    /// in the worktree that has it checked out, fetched otherwise. Never
    /// rewrites the branch.
    pub fn fast_forward_branch(
        &self,
        branch: &str,
    ) -> std::result::Result<(), komrade_git::GitError> {
        let git = self
            .git()
            .map_err(|_| komrade_git::GitError::NotARepository)?;
        let worktrees = git.list_worktrees()?;
        komrade_git::command::fast_forward_branch(&worktrees, branch)
    }

    /// Remove the worktree at `path`, one without a session, and the shell
    /// opened for it. Its branch stays.
    ///
    /// # Errors
    ///
    /// - [`RemoveWorktreeError::UncommittedChanges`] — Worktree has uncommitted changes (unless forced).
    /// - [`RemoveWorktreeError::UnpushedCommits`] — Worktree has unpushed commits (unless forced).
    /// - [`RemoveWorktreeError::GitRequired`] — No git repository available.
    /// - [`RemoveWorktreeError::Clone`] — It is a repository's own clone; see [`Client::remove_clone`].
    /// - [`RemoveWorktreeError::WorktreeFailed`] — Git refused.
    /// - [`RemoveWorktreeError::SessionsInside`] — Sessions that were handed a directory in it live there (also when forced).
    /// - [`RemoveWorktreeError::SessionsNotLoaded`] — Whether any does could not be read.
    pub async fn remove_worktree(
        &self,
        path: &std::path::Path,
        opts: RemoveWorktreeOpts,
    ) -> Result<(), RemoveWorktreeError> {
        remove_worktree::remove_worktree(&self.context, self.places(), path, opts).await
    }

    /// Remove the clone at `path`, the whole directory with its `.git`,
    /// and the shell opened for it. Needs no repository around it.
    ///
    /// # Errors
    ///
    /// - [`RemoveCloneError::NotAClone`] — Its `.git` is not a directory, e.g. a linked worktree.
    /// - [`RemoveCloneError::RemoveFailed`] — The directory could not be removed.
    /// - [`RemoveCloneError::SessionsInside`] — Sessions that were handed a directory in it live there.
    /// - [`RemoveCloneError::SessionsNotLoaded`] — Whether any does could not be read.
    pub async fn remove_clone(&self, path: &std::path::Path) -> Result<(), RemoveCloneError> {
        remove_clone::remove_clone(&self.context, self.places(), path).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn default_context_client_is_send_and_sync() {
        assert_send::<DefaultContext>();
        assert_sync::<DefaultContext>();
        assert_send::<Client<DefaultContext>>();
        assert_sync::<Client<DefaultContext>>();
    }
}
