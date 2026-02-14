use crate::config::Config;
use crate::git::{GitBackend, GitoxideBackend};
use crate::prelude::*;
use crate::window::SessionWindows;

mod remove;
pub use remove::{RemoveSessionError, RemoveSessionOpts, RemoveSessionOutput};

mod prune;
pub use prune::{PruneSessionsError, PruneSessionsOpts, PruneSessionsOutput};

mod start;
pub use start::{StartSessionError, StartSessionOpts, StartSessionOutput};

mod open;
pub use open::{OpenSessionAction, OpenSessionError, OpenSessionOpts, OpenSessionOutput};

mod list;
pub use list::{ListSessionsError, ListSessionsOpts, ListSessionsOutput};

use komrade_tmux::{TmuxContext, TmuxWindows, Windows};

/// Type alias for session confirmation callback.
type SessionConfirmFn = Box<dyn FnOnce(&Session) -> bool>;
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

    fn config(&self) -> &Config;
    fn git(&self) -> Result<&Self::Git, GitUnavailable>;
    fn sessions(&self) -> &Self::Sessions;
    fn windows(&self) -> Option<&SessionWindows<Self::Windows>>;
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

/// Default context using real implementations.
pub struct DefaultContext {
    config: Config,
    git: Option<GitoxideBackend>,
    sessions: Registry,
    windows: Option<SessionWindows<TmuxWindows<TmuxContext>>>,
}

impl DefaultContext {
    pub fn new(config: Config) -> Result<Self, ClientError> {
        let git = GitoxideBackend::open(None, config.git.clone()).ok();
        let sessions = Registry::new().or_raise(|| ClientError::SessionStoreFailed)?;

        let windows = TmuxWindows::open()
            .ok()
            .map(|w| SessionWindows::new(w, config.tmux.clone()));

        Ok(DefaultContext {
            config,
            git,
            sessions,
            windows,
        })
    }
}

impl Context for DefaultContext {
    type Git = GitoxideBackend;
    type Sessions = Registry;
    type Windows = TmuxWindows<TmuxContext>;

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
    /// Create a client with explicit context.
    pub fn new(context: C) -> Self {
        Client { context }
    }

    pub fn config(&self) -> &Config {
        self.context.config()
    }

    pub fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> Result<StartSessionOutput, StartSessionError> {
        start::start_session(&self.context, prompt, opts)
    }

    pub fn list_sessions(&self, opts: ListSessionsOpts) -> Result<Vec<Session>, ListSessionsError> {
        list::list_sessions(&self.context, opts)
    }

    pub fn open_session(
        &self,
        query: &str,
        opts: OpenSessionOpts,
    ) -> Result<OpenSessionOutput, OpenSessionError> {
        open::open_session(&self.context, query, opts)
    }

    pub fn prune_sessions(
        &self,
        opts: PruneSessionsOpts,
    ) -> Result<PruneSessionsOutput, PruneSessionsError> {
        prune::prune_sessions(&self.context, opts)
    }

    pub fn remove_session(
        &self,
        query: &str,
        opts: RemoveSessionOpts,
    ) -> Result<RemoveSessionOutput, RemoveSessionError> {
        remove::remove_session(&self.context, query, opts)
    }
}
