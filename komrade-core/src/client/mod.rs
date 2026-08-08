use crate::config::Config;
use crate::prelude::*;
use crate::window::SessionWindows;
use crate::worktree::WorktreeManager;
use komrade_dtach::DtachBackend;
use komrade_git::{GitBackend, GitoxideBackend};
use komrade_pty::PtyBackend;
use std::sync::Arc;

mod remove;
pub use remove::{
    RemoveSessionError, RemoveSessionInfo, RemoveSessionOpts, RemoveSessionOutput, SessionInfo,
    WindowInfo,
};

mod prune;
pub use prune::{PruneSessionsError, PruneSessionsOpts, PruneSessionsOutput};

mod start;
pub use start::{StartSessionError, StartSessionOpts, StartSessionOutput};

mod open;
pub use open::{OpenSessionAction, OpenSessionError, OpenSessionOpts, OpenSessionOutput};

mod cd;
pub use cd::{CdSessionError, CdSessionOpts, CdSessionOutput};

mod list;
pub use list::{ListSessionsError, ListSessionsOpts, ListSessionsOutput, SessionEntry};

mod sessionize;
pub use sessionize::SessionizeError;

use komrade_tmux::{TmuxContext, TmuxPtyBackend, TmuxWindows, Windows};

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

/// Core context providing access to config, git, sessions, and windows.
pub trait Context {
    type Git: GitBackend;
    type Sessions: SessionStore;
    type Windows: Windows;
    type Pty: PtyBackend;

    fn config(&self) -> &Config;
    fn git(&self) -> Result<&Self::Git, GitUnavailable>;
    fn sessions(&self) -> &Self::Sessions;
    fn windows(&self) -> Option<&SessionWindows<Self::Windows>>;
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

/// Default context using dtach PTY backend.
pub struct DefaultContext {
    config: Config,
    git: Option<GitoxideBackend>,
    sessions: Registry,
    windows: Option<SessionWindows<TmuxWindows<TmuxContext>>>,
    pty: Option<DtachBackend>,
}

impl DefaultContext {
    pub fn new(config: Config) -> Result<Self, ClientError> {
        let git = GitoxideBackend::open(None, config.git.options.clone()).ok();
        let sessions = Registry::new().or_raise(|| ClientError::SessionStoreFailed)?;

        let windows = TmuxWindows::open(config.tmux.clone())
            .ok()
            .map(SessionWindows::new);

        let pty = DtachBackend::new().ok();

        Ok(DefaultContext {
            config,
            git,
            sessions,
            windows,
            pty,
        })
    }
}

impl Context for DefaultContext {
    type Git = GitoxideBackend;
    type Sessions = Registry;
    type Windows = TmuxWindows<TmuxContext>;
    type Pty = DtachBackend;

    fn config(&self) -> &Config {
        &self.config
    }

    fn git(&self) -> Result<&GitoxideBackend, GitUnavailable> {
        self.git.as_ref().ok_or(GitUnavailable.into())
    }

    fn sessions(&self) -> &Registry {
        &self.sessions
    }

    fn windows(&self) -> Option<&SessionWindows<TmuxWindows<TmuxContext>>> {
        self.windows.as_ref()
    }

    fn pty(&self) -> Option<&DtachBackend> {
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

/// Context using tmux as both PTY backend and window manager.
pub struct FullTmuxContext {
    config: Config,
    git: Option<GitoxideBackend>,
    sessions: Registry,
    windows: Option<SessionWindows<TmuxWindows<TmuxContext>>>,
    pty: Option<TmuxPtyBackend<TmuxContext>>,
}

impl FullTmuxContext {
    pub fn new(config: Config) -> Result<Self, ClientError> {
        let git = GitoxideBackend::open(None, config.git.options.clone()).ok();
        let sessions = Registry::new().or_raise(|| ClientError::SessionStoreFailed)?;

        let tmux_ctx = Arc::new(TmuxContext::new(config.tmux.clone()));

        let windows = std::env::var("TMUX")
            .ok()
            .map(|_| SessionWindows::new(TmuxWindows::new(Arc::clone(&tmux_ctx))));

        let pty = Some(TmuxPtyBackend::new(Arc::clone(&tmux_ctx)));

        Ok(FullTmuxContext {
            config,
            git,
            sessions,
            windows,
            pty,
        })
    }
}

impl Context for FullTmuxContext {
    type Git = GitoxideBackend;
    type Sessions = Registry;
    type Windows = TmuxWindows<TmuxContext>;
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

    fn windows(&self) -> Option<&SessionWindows<TmuxWindows<TmuxContext>>> {
        self.windows.as_ref()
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
    /// Create a client from config.
    pub fn from_config(config: Config) -> Result<Self, ClientError> {
        let context = DefaultContext::new(config)?;
        Ok(Client { context })
    }
}

impl<C: Context> Client<C> {
    /// Create a client with an explicit [`Context`].
    ///
    /// This is the primary way to construct a `Client` in tests or when you need
    /// full control over the backing implementations (git, sessions, windows).
    ///
    /// For production use, prefer [`Client::from_config`] on `Client<DefaultContext>`,
    /// which auto-discovers git repos and tmux availability.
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

    /// Open (or switch to) a tmux session for a session's worktree.
    ///
    /// Mirrors the tmux-sessionizer workflow: create-or-switch a tmux session
    /// named after the worktree directory, rooted at the worktree path.
    pub fn sessionize(&self, query: &str) -> Result<Session, SessionizeError> {
        sessionize::sessionize(&self.context, query)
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
    /// 4. **Window creation** (optional) — If `opts.open` is true and tmux is available,
    ///    creates or switches to a tmux window for the session. The window is tagged with
    ///    the `@komrade_session` option.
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
    /// directory name, branch name, or prompt words — see [`SessionMatch`]) and
    /// switches to its tmux window. If the session doesn't have a tmux window yet,
    /// one is created.
    ///
    /// The returned [`OpenSessionAction`] indicates whether the window was newly
    /// created or an existing window was switched to.
    ///
    /// # Errors
    ///
    /// - [`OpenSessionError::NotFound`] — No session matches the query.
    /// - [`OpenSessionError::Ambiguous`] — Multiple sessions match.
    /// - [`OpenSessionError::Stale`] — The matched session's worktree no longer exists.
    /// - [`OpenSessionError::WindowsUnavailable`] — Not running inside tmux.
    /// - [`OpenSessionError::CreateWindowFailed`] — Failed to create a tmux window.
    /// - [`OpenSessionError::SelectWindowFailed`] — Failed to switch to the window.
    pub fn open_session(
        &self,
        query: &str,
        opts: OpenSessionOpts,
    ) -> Result<OpenSessionOutput, OpenSessionError> {
        open::open_session(&self.context, query, opts)
    }

    /// Resolve the worktree directory of a session by query.
    ///
    /// Looks up sessions by `query` (same matching as [`open_session`](Self::open_session):
    /// session ID, ID prefix, directory name, branch name, or prompt words — see
    /// [`SessionMatch`](crate::session::SessionMatch)) and returns the **first** match.
    /// Unlike `open_session`, multiple matches are not an error.
    ///
    /// This backs the `komrade cd` command, which prints the resolved directory so a
    /// shell wrapper can `cd` into it (a child process cannot change its parent shell's
    /// working directory).
    ///
    /// # Errors
    ///
    /// - [`CdSessionError::NotFound`] — No session matches the query.
    /// - [`CdSessionError::Stale`] — The matched session's worktree no longer exists.
    pub fn cd_session(
        &self,
        query: &str,
        opts: CdSessionOpts,
    ) -> Result<CdSessionOutput, CdSessionError> {
        cd::cd_session(&self.context, query, opts)
    }

    /// Prune stale sessions.
    ///
    /// Finds all sessions whose worktree path no longer exists on disk and removes
    /// them from the registry. If the stale session has an associated tmux window,
    /// that window is killed too.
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
    /// 4. **Window cleanup** — Kills the associated tmux window if one exists.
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

    #[test]
    fn full_tmux_context_client_is_send_and_sync() {
        assert_send::<FullTmuxContext>();
        assert_sync::<FullTmuxContext>();
        assert_send::<Client<FullTmuxContext>>();
        assert_sync::<Client<FullTmuxContext>>();
    }
}
