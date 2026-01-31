use std::path::Path;

use crate::prelude::*;

mod remove;
pub use remove::{RemoveSessionError, RemoveSessionOpts, RemoveSessionOutput};

mod prune;
pub use prune::{PruneSessionsError, PruneSessionsOpts, PruneSessionsOutput};

mod start;
pub use start::{StartSessionError, StartSessionOpts, StartSessionOutput};

mod open;
pub use open::{OpenSessionError, OpenSessionOpts, OpenSessionOutput};

mod list;
pub use list::{ListSessionsError, ListSessionsOpts, ListSessionsOutput};

use komrade_tmux::{Tmux, TmuxBackend};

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

pub struct KomradeClient<C: Context> {
    config: Config,
    context: C,
}

impl KomradeClient<DefaultContext> {
    pub fn open<P: AsRef<Path>>(
        path: P,
        config: &Config,
    ) -> Result<KomradeClient<DefaultContext>, ClientError> {
        let context = DefaultContext::new(path, &config)?;

        let client = KomradeClient { config, context };

        Ok(client)
    }
}

pub trait Client {
    fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> Result<StartSessionOutput, StartSessionError>;

    /// List sessions.
    fn list_sessions(&self, opts: ListOpts) -> Result<Vec<Session>, ListSessionsError>;

    /// Opens an existing session that matches the given query.
    fn open_session(
        &self,
        query: &str,
        opts: OpenSessionOpts,
    ) -> Result<OpenSessionOutput, OpenSessionError>;

    fn prune_sessions(
        &self,
        opts: PruneSessionsOpts,
    ) -> Result<PruneSessionsOutput, PruneSessionsError>;

    fn remove_session(
        &self,
        id: SessionId,
        opts: RemoveSessionOpts,
    ) -> Result<RemoveSessionOutput, RemoveSessionError>;
}

pub trait Context {
    type Git: GitBackend;
    type Tmux: TmuxBackend;
    type Sessions: SessionStore;

    fn config(&self) -> &Config;
    fn git(&self) -> Result<&Git, GitUnavailable>;
    fn tmux(&self) -> Result<&Tmux, TmuxUnavailable>;
    fn sessions(&self) -> Result<&Sessions, SessionsUnavailable>;
    fn worktrees(&self) -> Result<&WorktreeManager, WorktreesUnavailable>;
}

#[derive(Error, Debug)]
#[error("Git repository not available")]
pub struct GitUnavailable;
#[derive(Error, Debug)]
#[error("tmux not available")]
pub struct TmuxUnavailable;
#[derive(Error, Debug)]
#[error("sessions not available")]
pub struct SessionsUnavailable;
#[derive(Error, Debug)]
#[error("worktrees not available")]
pub struct WorktreesUnavailable;

#[derive(Debug)]
pub struct DefaultContext {
    cfg: Config,
    git: Option<GitOxideBackend>,
    tmux: Option<Tmux>,
    sessions: Registry,
}

impl DefaultContext {
    pub fn new<P: AsRef<Path>>(path: P, cfg: &Config) -> Result<Self, ClientError> {
        let git = GitOxideBackend::new(path.as_ref(), cfg)?;
        let tmux = Tmux::new(cfg)?;
        let sessions = Registry::new(cfg)?;

        Ok(DefaultContext {
            cfg,
            git,
            tmux,
            sessions,
        })
    }
}

impl Context for DefaultContext {
    type Git = GitoxideBackend;
    type Tmux = tmux_komrade::Tmux;
    type Sessions: Registry;

    fn config(&self) -> &Config {
        &self.config
    }

    fn git(&self) -> Result<&Git, GitUnavailable> {
        self.git.as_ref().ok_or(GitUnavailable)
    }

    fn tmux(&self) -> Result<&Tmux, TmuxUnavailable> {
        self.tmux.as_ref().ok_or(TmuxUnavailable)
    }

    fn sessions(&self) -> Result<&Sessions, SessionsUnavailable> {
        Ok(sessions)
    }

    fn worktrees(&self) -> Result<WorktreeManager<Git>, WorktreesUnavailable> {
        let git = self.git().or_raise(|| WorktreesUnavailable)?;
        let worktrees = WorktreeManager::new(git)?;
        Ok(&worktrees)
    }
}

impl Client for KomradeClient<C>
where
    C: Context,
{
    fn list_sessions(&self, opts: ListOpts) -> Result<Vec<Session>, RegistryError> {
        list::list_sessions(&self.context, opts)
    }

    fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> Result<StartSessionOutput, StartSessionError> {
        start::start_session(&self.context, prompt, opts)
    }

    fn open_session(
        &self,
        query: &str,
        opts: OpenSessionOpts,
    ) -> Result<OpenSessionOutput, OpenSessionError> {
        open::open_session(&self.context, query, opts)
    }

    fn prune_sessions(
        &self,
        opts: PruneSessionsOpts,
    ) -> Result<PruneSessionsOutput, PruneSessionsError> {
        prune::prune_sessions(&self.context, opts)
    }
}
