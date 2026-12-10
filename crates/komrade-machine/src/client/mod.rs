use crate::config::Config;
use crate::prelude::*;
use crate::worktree::WorktreeManager;
use komrade_dirs::KomradeDirs;
use komrade_git::{GitBackend, GitoxideBackend};
use komrade_pty::PtyBackend;
use std::sync::Arc;

pub use crate::lobby::Lobby;
mod remove;
pub use remove::{
    Caller, RemoveSessionError, RemoveSessionInfo, RemoveSessionOpts, RemoveSessionOutput,
    SessionInfo,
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
pub(crate) use start::free_pty_name;
pub use start::{StartSessionError, StartSessionOpts, StartSessionOutput};

mod open;
pub use open::{OpenMode, OpenSessionError, OpenSessionOpts, OpenSessionOutput};

mod list;
pub use list::{ListSessionsError, ListSessionsOpts, ListSessionsOutput, SessionEntry};

mod windows;
pub use windows::SessionWindowError;

mod orphan;
pub use orphan::OrphanSessionError;

use komrade_tmux::{TmuxContext, TmuxPtyBackend};

/// Type alias for session confirmation callback.
type SessionConfirmFn = Box<dyn FnOnce(&RemoveSessionInfo) -> bool>;
/// Type alias for sessions list confirmation callback.
type SessionsConfirmFn = Box<dyn FnOnce(&[Session]) -> bool>;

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

/// Default context: real git, the file registry, and sessions as tmux
/// sessions on the default tmux server.
pub struct DefaultContext {
    config: Config,
    git: Option<GitoxideBackend>,
    sessions: Registry,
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
            Registry::with_path(dirs.sessions()).or_raise(|| ClientError::SessionStoreFailed)?;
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
    type Sessions = Registry;
    type Pty = TmuxPtyBackend<TmuxContext>;

    fn config(&self) -> &Config {
        &self.config
    }

    fn git(&self) -> Result<&GitoxideBackend, GitUnavailable> {
        self.git.as_ref().ok_or(GitUnavailable.into())
    }

    fn sessions(&self) -> &Registry {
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
}

impl<C: Context> Client<C> {
    pub fn with_context(context: C) -> Self {
        Client { context }
    }
}

impl Client<DefaultContext> {
    /// Create a client from config, keeping sessions in `dirs`.
    pub fn from_config(config: Config, dirs: &KomradeDirs) -> Result<Self, ClientError> {
        let context = DefaultContext::new(config, dirs)?;
        Ok(Client { context })
    }

    /// Create a client for the repository containing `worktree`.
    pub fn from_config_in(
        config: Config,
        dirs: &KomradeDirs,
        worktree: &std::path::Path,
    ) -> Result<Self, ClientError> {
        let context = DefaultContext::in_worktree(config, dirs, worktree)?;
        Ok(Client { context })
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
        Client { context }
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
    /// This is the main entry point for creating a new komrade session. It performs
    /// the following steps in order:
    ///
    /// 1. **Branch resolution** — Derives a branch name from the `prompt` using
    ///    [`BranchNameBuilder`](crate::branch::BranchNameBuilder), or uses `opts.branch`
    ///    if provided explicitly. Branch conflicts are resolved according to
    ///    [`OnConflict`](crate::config::OnConflict) (suffix or error).
    /// 2. **Worktree creation** — Creates a new git worktree via [`WorktreeManager`],
    ///    including copying any configured files (e.g. `.env`, `node_modules`).
    /// 3. **Session persistence** — Saves a [`Session`] record to the [`SessionStore`]
    ///    with the worktree path, branch name, prompt, and source path.
    /// 4. **PTY** — Starts the session's shell as a detached tmux session named after
    ///    the worktree (with a numeric suffix if that name is taken) and stores the name.
    /// 5. **Switch** (optional) — If `opts.switch` is true, switches the active tmux
    ///    client to the new session.
    ///
    /// # Errors
    ///
    /// - [`StartSessionError::GitRequired`] — No git repository available.
    /// - [`StartSessionError::WorktreeFailed`] — Worktree or branch creation failed.
    /// - [`StartSessionError::SessionFailed`] — Failed to persist the session.
    pub fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> Result<StartSessionOutput, StartSessionError> {
        start::start_session(&self.context, prompt, opts)
    }

    /// List sessions from the registry.
    ///
    /// Returns all sessions, optionally filtering out stale ones (sessions whose
    /// worktree path no longer exists on disk) via `opts.include_stale`.
    /// By default, stale sessions are included.
    ///
    /// Sessions are sorted by creation time, newest first.
    pub async fn list_sessions(
        &self,
        opts: ListSessionsOpts,
    ) -> Result<Vec<SessionEntry>, ListSessionsError> {
        list::list_sessions(&self.context, opts).await
    }

    /// Open an existing session by query.
    ///
    /// Looks up a session by `query` (which can match against session ID, ID prefix,
    /// directory name, branch name, or prompt words — see [`SessionMatch`]), restarts
    /// its tmux session if it is gone, and then either switches the active tmux client
    /// to it or attaches the current terminal, per [`OpenSessionOpts::mode`].
    ///
    /// # Errors
    ///
    /// - [`OpenSessionError::NotFound`] — No session matches the query.
    /// - [`OpenSessionError::Ambiguous`] — Multiple sessions match.
    /// - [`OpenSessionError::Stale`] — The matched session's worktree no longer exists.
    /// - [`OpenSessionError::PtyUnavailable`] — No PTY backend.
    /// - [`OpenSessionError::RespawnPtyFailed`] — The session was gone and restarting it failed.
    /// - [`OpenSessionError::SwitchFailed`] / [`OpenSessionError::AttachFailed`] — Showing it failed.
    pub fn open_session(
        &self,
        query: &str,
        opts: OpenSessionOpts,
    ) -> Result<OpenSessionOutput, OpenSessionError> {
        open::open_session(&self.context, query, opts)
    }

    /// The live session started with `owner` (see [`StartSessionOpts::owner`]), if any.
    pub fn find_session_by_owner(&self, owner: &str) -> Result<Option<Session>, StartSessionError> {
        start::find_by_owner(&self.context, owner)
    }

    /// The windows of `session`, each running or finished; empty if its tmux
    /// session is gone.
    pub fn session_windows(
        &self,
        session: &Session,
    ) -> Result<Vec<komrade_pty::PtyWindow>, SessionWindowError> {
        windows::windows(&self.context, session)
    }

    /// Run `cmd` in a new window called `window` of `session`, in its worktree.
    /// The window keeps its output and exit status after the command ends.
    pub fn run_in_session(
        &self,
        session: &Session,
        window: &str,
        cmd: &str,
    ) -> Result<(), SessionWindowError> {
        windows::run(&self.context, session, window, cmd)
    }

    /// Kill the window called `window` of `session`.
    pub fn kill_session_window(
        &self,
        session: &Session,
        window: &str,
    ) -> Result<(), SessionWindowError> {
        windows::kill(&self.context, session, window)
    }

    /// Rename the window called `window` of `session` to `to`.
    pub fn rename_session_window(
        &self,
        session: &Session,
        window: &str,
        to: &str,
    ) -> Result<(), SessionWindowError> {
        windows::rename(&self.context, session, window, to)
    }

    /// Orphan `session`: clear its owner, so it lives on as a plain session
    /// that its former owner no longer manages. It keeps running.
    pub fn orphan_session(&self, session: &Session) -> Result<Session, OrphanSessionError> {
        orphan::orphan(&self.context, session)
    }

    /// Prune stale sessions.
    ///
    /// Finds all sessions whose worktree path no longer exists on disk and removes
    /// them from the registry, killing their tmux sessions if still running.
    ///
    /// Supports dry-run mode (`opts.dry_run`) which identifies stale sessions without
    /// actually removing them, and an optional confirmation callback (`opts.confirm`)
    /// that receives the list of stale sessions before deletion proceeds.
    ///
    /// Returns the list of pruned (or would-be-pruned) sessions.
    pub fn prune_sessions(
        &self,
        opts: PruneSessionsOpts,
    ) -> Result<PruneSessionsOutput, PruneSessionsError> {
        prune::prune_sessions(&self.context, opts)
    }

    /// Remove a session by query.
    ///
    /// Looks up a session by `query` (same matching as [`open_session`](Self::open_session))
    /// and performs a full teardown:
    ///
    /// 1. **Safety checks** — Unless `opts.force` is true, checks for uncommitted changes
    ///    and unpushed commits in the worktree, refusing to remove if either is found.
    /// 2. **Worktree removal** — Removes the git worktree (and its branch) via
    ///    `git worktree remove`. Skipped for stale sessions.
    /// 3. **Registry cleanup** — Removes the session record from the [`SessionStore`].
    ///
    /// An optional confirmation callback (`opts.confirm`) is called before any
    /// destructive action takes place.
    ///
    /// # Errors
    ///
    /// - [`RemoveSessionError::NotFound`] — No session matches the query.
    /// - [`RemoveSessionError::Ambiguous`] — Multiple sessions match.
    /// - [`RemoveSessionError::Cancelled`] — Confirmation callback returned false.
    /// - [`RemoveSessionError::UncommittedChanges`] — Worktree has uncommitted changes
    ///   (use `force` to override).
    /// - [`RemoveSessionError::UnpushedCommits`] — Worktree has unpushed commits
    ///   (use `force` to override).
    /// - [`RemoveSessionError::GitRequired`] — No git repository available (non-stale only).
    /// - [`RemoveSessionError::WorktreeFailed`] — Git worktree removal failed.
    pub fn remove_session(
        &self,
        query: &str,
        opts: RemoveSessionOpts,
    ) -> Result<RemoveSessionOutput, RemoveSessionError> {
        remove::remove_session(&self.context, query, opts)
    }

    /// The komrade session the caller is in; what [`Self::stop_session`]
    /// stops. Its worktree is where git should be opened to stop it.
    pub fn session_of(&self, caller: &Caller) -> Result<Session, StopSessionError> {
        stop::session_of(&self.context, caller)
    }

    /// Remove the session the caller is in, and send them to the lobby.
    ///
    /// # Errors
    ///
    /// - [`StopSessionError::OutsideAnySession`] — The caller is in no PTY session.
    /// - [`StopSessionError::NotAKomradeSession`] — The caller's session is none of komrade's.
    /// - [`StopSessionError::Cancelled`] — Work would be lost and the answer was no.
    pub fn stop_session(
        &self,
        opts: StopSessionOpts,
    ) -> Result<StopSessionOutput, StopSessionError> {
        stop::stop_session(&self.context, opts)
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
    pub fn remove_worktree(
        &self,
        path: &std::path::Path,
        opts: RemoveWorktreeOpts,
    ) -> Result<(), RemoveWorktreeError> {
        remove_worktree::remove_worktree(&self.context, path, opts)
    }

    /// Remove the clone at `path`, the whole directory with its `.git`,
    /// and the shell opened for it. Needs no repository around it.
    ///
    /// # Errors
    ///
    /// - [`RemoveCloneError::NotAClone`] — Its `.git` is not a directory, e.g. a linked worktree.
    /// - [`RemoveCloneError::RemoveFailed`] — The directory could not be removed.
    pub fn remove_clone(&self, path: &std::path::Path) -> Result<(), RemoveCloneError> {
        remove_clone::remove_clone(&self.context, path)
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
