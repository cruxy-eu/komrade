//! Komrade client for interacting with sessions.
#![allow(clippy::collapsible_if)]

use crate::ConfigResolver;
use crate::branch::BranchNameBuilder;
use crate::config::{Config, OnConflict};
use crate::git::{GitBackend, GitoxideBackend};
use crate::prelude::*;
use crate::session::{ListOpts, Registry, RegistryError, Session};
use crate::worktree::{CreateOptions, WorktreeManager};
use komrade_tmux::{TmuxError, TmuxWindow, Window, generate_window_name};
use std::path::PathBuf;
use thiserror::Error;

/// Tmux window option key used to associate a tmux window with a komrade session.
/// This allows finding and managing tmux windows for sessions.
const TMUX_SESSION_ID_KEY: &str = "@komrade_session";

/// Type alias for session confirmation callback.
type SessionConfirmFn = Box<dyn FnOnce(&Session) -> bool>;
/// Type alias for sessions list confirmation callback.
type SessionsConfirmFn = Box<dyn FnOnce(&[Session]) -> bool>;

#[derive(Error, Debug)]
pub enum ClientError {
    #[error("Failed to load configuration")]
    ConfigFailed,
    #[error("Failed to open git repository")]
    GitFailed,
    #[error("Failed to initialize session store")]
    SessionStoreFailed,
}

#[derive(Error, Debug)]
#[error("Git repository not available")]
pub struct GitUnavailable;

#[derive(Error, Debug)]
pub enum RemoveSessionError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Multiple sessions match '{0}'")]
    Ambiguous(String, Vec<Session>),
    #[error("Removal cancelled")]
    Cancelled,
    #[error("Session has uncommitted changes. Use --force to remove anyway.")]
    UncommittedChanges,
    #[error("Session has unpushed commits. Use --force to remove anyway.")]
    UnpushedCommits,
    #[error("Failed to remove worktree")]
    WorktreeFailed,
    #[error("This operation requires a git repository")]
    GitRequired,
}

#[derive(Default)]
pub struct RemoveSessionOpts {
    pub force: bool,
    pub confirm: Option<SessionConfirmFn>,
}

impl RemoveSessionOpts {
    pub fn force(mut self, force: bool) -> Self {
        self.force = force;
        self
    }

    pub fn confirm<F: FnOnce(&Session) -> bool + 'static>(mut self, f: F) -> Self {
        self.confirm = Some(Box::new(f));
        self
    }
}

#[derive(Debug)]
pub struct RemoveSessionOutput {
    pub session: Session,
}

#[derive(Error, Debug)]
pub enum PruneSessionsError {
    #[error("Pruning cancelled")]
    Cancelled,
    #[error("Failed to prune sessions")]
    PruneFailed,
}

#[derive(Default)]
pub struct PruneSessionsOpts {
    pub dry_run: bool,
    pub confirm: Option<SessionsConfirmFn>,
}

impl PruneSessionsOpts {
    pub fn dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    pub fn confirm<F: FnOnce(&[Session]) -> bool + 'static>(mut self, f: F) -> Self {
        self.confirm = Some(Box::new(f));
        self
    }
}

#[derive(Debug)]
pub struct PruneSessionsOutput {
    pub sessions: Vec<Session>,
    pub dry_run: bool,
}

#[derive(Error, Debug)]
pub enum StartSessionError {
    #[error("Failed to create branch")]
    BranchFailed,
    #[error("Failed to create worktree")]
    WorktreeFailed,
    #[error("Failed to create session")]
    SessionFailed,
    #[error("This operation requires a git repository")]
    GitRequired,
}

#[derive(Error, Debug)]
pub enum OpenSessionError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Multiple sessions match '{0}'")]
    Ambiguous(String, Vec<Session>),
    #[error("Session is stale (worktree no longer exists)")]
    Stale(Session),
    #[error("Not inside a tmux session")]
    NotInsideTmux,
    #[error("Failed to interact with tmux")]
    TmuxFailed(#[from] TmuxError),
}

/// Whether the session window was newly created or switched to an existing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenSessionAction {
    /// Switched to an existing tmux window
    Switched,
    /// Created a new tmux window
    Created,
}

pub struct OpenSessionOutput {
    pub session: Session,
    pub action: OpenSessionAction,
}


#[derive(Default)]
pub struct StartSessionOpts {
    pub branch: Option<String>,
    pub cwd: Option<PathBuf>,
}

impl StartSessionOpts {
    pub fn branch(mut self, branch: impl Into<String>) -> Self {
        self.branch = Some(branch.into());
        self
    }

    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }
}

#[derive(Debug)]
pub struct StartSessionOutput {
    pub session: Session,
    pub config: Config,
}

/// Client for komrade operations.
pub struct Client {
    config: Config,
    registry: Registry,
    git: Option<Box<dyn GitBackend>>,
}

impl Client {
    /// Create a new client with the default config.
    pub fn new() -> Result<Self, ClientError> {
        let config = ConfigResolver::load(None).or_raise(|| ClientError::ConfigFailed)?;
        Self::from_config(config)
    }

    /// Create a client from a config file path.
    pub fn from_config_path(path: impl Into<PathBuf>) -> Result<Self, ClientError> {
        let config =
            ConfigResolver::load(Some(path.into())).or_raise(|| ClientError::ConfigFailed)?;
        Self::from_config(config)
    }

    /// Create a client from a config.
    pub fn from_config(config: Config) -> Result<Self, ClientError> {
        use crate::git::GitError;

        let git = match Self::open_git(&config) {
            Ok(backend) => Some(backend),
            Err(GitError::NotARepository) => None,
            Err(e) => return Err(e).or_raise(|| ClientError::GitFailed),
        };
        let registry = Registry::new().or_raise(|| ClientError::SessionStoreFailed)?;
        Ok(Self {
            config,
            registry,
            git,
        })
    }

    fn open_git(config: &Config) -> std::result::Result<Box<dyn GitBackend>, crate::git::GitError> {
        use crate::worktree::expand_path;
        let backend = match (&config.worktree.repo, &config.config_dir) {
            (Some(repo_path), Some(config_dir)) => {
                let resolved = expand_path(repo_path, config_dir);
                GitoxideBackend::open(Some(&resolved), config.git.clone())?
            }
            _ => GitoxideBackend::open(None, config.git.clone())?,
        };
        Ok(Box::new(backend))
    }

    /// Use a custom git backend (for testing).
    pub fn with_backend(mut self, git: impl GitBackend + 'static) -> Self {
        self.git = Some(Box::new(git));
        self
    }

    /// Use a custom registry (for testing).
    pub fn with_registry(mut self, registry: Registry) -> Self {
        self.registry = registry;
        self
    }

    /// Get the config.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Get the git backend, or an error if not available.
    fn require_git(&self) -> Result<&dyn GitBackend, GitUnavailable> {
        self.git
            .as_deref()
            .ok_or(GitUnavailable)
            .map_err(Exn::new)
    }

    /// List sessions.
    pub fn list_sessions(&self, opts: ListOpts) -> Result<Vec<Session>, RegistryError> {
        self.registry.list(opts).map_err(Exn::new)
    }

    /// Remove a session by query.
    pub fn remove_session(
        &self,
        query: &str,
        opts: RemoveSessionOpts,
    ) -> Result<RemoveSessionOutput, RemoveSessionError> {
        // Find session
        let session = match self.registry.find_one(query) {
            Ok(s) => s,
            Err(RegistryError::NotFound(q)) => bail!(RemoveSessionError::NotFound(q)),
            Err(RegistryError::Ambiguous(q, sessions)) => {
                bail!(RemoveSessionError::Ambiguous(q, sessions))
            }
            Err(e) => return Err(e).or_raise(|| RemoveSessionError::WorktreeFailed),
        };

        // Confirmation
        if let Some(confirm) = opts.confirm {
            if !confirm(&session) {
                bail!(RemoveSessionError::Cancelled);
            }
        }

        // Check worktree status and remove (skip for stale sessions)
        if !session.is_stale() {
            let git = self.require_git().or_raise(|| RemoveSessionError::GitRequired)?;

            let has_uncommitted = git
                .has_uncommitted_changes(&session.path)
                .or_raise(|| RemoveSessionError::WorktreeFailed)?;
            if !opts.force && has_uncommitted {
                bail!(RemoveSessionError::UncommittedChanges);
            }

            let has_unpushed = git
                .has_unpushed_commits(&session.path)
                .or_raise(|| RemoveSessionError::WorktreeFailed)?;
            if !opts.force && has_unpushed {
                bail!(RemoveSessionError::UnpushedCommits);
            }

            git.remove_worktree(&session.path, opts.force)
                .or_raise(|| RemoveSessionError::WorktreeFailed)?;
        }

        // Remove from registry
        self.registry
            .remove(&session.id)
            .or_raise(|| RemoveSessionError::WorktreeFailed)?;

        // Kill tmux window if it exists
        if let Ok(Some(window)) = Window::find_by(TMUX_SESSION_ID_KEY, session.id.as_str()) {
            if let Err(e) = window.kill() {
                tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
            }
        }

        Ok(RemoveSessionOutput { session })
    }

    /// Open an existing session by query.
    ///
    /// This will find or create a tmux window for the session.
    pub fn open_session(&self, query: &str) -> Result<OpenSessionOutput, OpenSessionError> {
        // Check if we're inside tmux
        if !TmuxWindow::is_inside_tmux() {
            bail!(OpenSessionError::NotInsideTmux);
        }

        // Find session
        let session = match self.registry.find_one(query) {
            Ok(s) => s,
            Err(RegistryError::NotFound(q)) => bail!(OpenSessionError::NotFound(q)),
            Err(RegistryError::Ambiguous(q, sessions)) => {
                bail!(OpenSessionError::Ambiguous(q, sessions))
            }
            Err(_) => bail!(OpenSessionError::NotFound(query.to_string())),
        };

        // Check if stale
        if session.is_stale() {
            bail!(OpenSessionError::Stale(session));
        }

        // Try to find existing tmux window for this session
        let existing_window = Window::find_by(TMUX_SESSION_ID_KEY, session.id.as_str())
            .map_err(OpenSessionError::TmuxFailed)?;

        if let Some(window) = existing_window {
            // Window exists, switch to it
            window.select().map_err(OpenSessionError::TmuxFailed)?;
            return Ok(OpenSessionOutput {
                session,
                action: OpenSessionAction::Switched,
            });
        }

        // Create a new window
        let tmux = TmuxWindow::new(&self.config.tmux);
        let name_source = if session.prompt.is_empty() {
            session.dir_name().unwrap_or(session.short_id())
        } else {
            &session.prompt
        };
        let window_name =
            generate_window_name(name_source).map_err(OpenSessionError::TmuxFailed)?;

        // Check if a layout is configured
        let layout = tmux
            .load_layout(self.config.config_dir.as_deref())
            .map_err(OpenSessionError::TmuxFailed)?;

        let window_id = if let Some(layout) = layout {
            tmux.create_with_layout(&window_name, &session.path, &layout)
                .map_err(OpenSessionError::TmuxFailed)?
        } else {
            tmux.create(&window_name, &session.path)
                .map_err(OpenSessionError::TmuxFailed)?
        };

        // Store session ID in window option for later lookup
        let window = Window::from_id(&window_id);
        if let Err(e) = window.set_option(TMUX_SESSION_ID_KEY, session.id.as_str()) {
            tracing::debug!(session_id = %session.id, window_id = %window_id, error = %e, "Failed to set tmux window option");
        }

        Ok(OpenSessionOutput {
            session,
            action: OpenSessionAction::Created,
        })
    }

    /// Start a new session.
    #[tracing::instrument(skip_all, fields(prompt))]
    pub fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> Result<StartSessionOutput, StartSessionError> {
        use crate::git::GitError;

        let git = self.require_git().or_raise(|| StartSessionError::GitRequired)?;

        // Build branch name
        let explicit_branch = opts.branch.is_some();
        let (mut branch_name, mut dir_name) = if let Some(branch) = opts.branch.clone() {
            let dir = branch.replace('/', "-");
            (branch, dir)
        } else {
            let mut builder = BranchNameBuilder::new(&self.config.branch);
            builder.parse_input(prompt);
            (builder.build(), builder.worktree_dir_name())
        };

        let current_branch = git.current_branch().ok();

        // Handle branch conflicts
        // When branch is auto-generated (not explicit), always use suffix to find unique name
        // When branch is explicitly specified, use the configured on_conflict behavior
        let branch_exists = git
            .branch_exists(&branch_name)
            .or_raise(|| StartSessionError::BranchFailed)?;

        if branch_exists {
            let conflict_strategy = if explicit_branch {
                self.config.branch.on_conflict
            } else {
                OnConflict::Suffix
            };

            match conflict_strategy {
                OnConflict::Error => {
                    return Err(GitError::BranchExists(branch_name.clone()))
                        .or_raise(|| StartSessionError::BranchFailed);
                }
                OnConflict::Reuse => {
                    let sessions = self
                        .registry
                        .list(ListOpts::new())
                        .or_raise(|| StartSessionError::SessionFailed)?;
                    if let Some(existing) = sessions.iter().find(|s| s.branch == branch_name) {
                        return Ok(StartSessionOutput {
                            session: existing.clone(),
                            config: self.config.clone(),
                        });
                    }
                }
                OnConflict::Suffix => {
                    let base_branch = branch_name.clone();
                    let base_dir = dir_name.clone();
                    let mut suffix = 2;
                    loop {
                        let exists = git
                            .branch_exists(&branch_name)
                            .or_raise(|| StartSessionError::BranchFailed)?;
                        if !exists {
                            break;
                        }
                        branch_name = format!("{}-{}", base_branch, suffix);
                        dir_name = format!("{}-{}", base_dir, suffix);
                        suffix += 1;
                        if suffix > 100 {
                            return Err(GitError::BranchExists(format!(
                                "{} (too many conflicts)",
                                base_branch
                            )))
                            .or_raise(|| StartSessionError::BranchFailed);
                        }
                    }
                }
            }
        }

        // Create worktree
        let worktree_manager = WorktreeManager::new(
            git,
            &self.config.worktree,
            self.config.config_dir.as_deref(),
        );
        let worktree_result = worktree_manager
            .create(
                &branch_name,
                &dir_name,
                CreateOptions {
                    current_worktree: opts.cwd.as_deref(),
                    source_branch: current_branch.as_deref(),
                },
            )
            .or_raise(|| StartSessionError::WorktreeFailed)?;

        // Save session
        let mut builder = Session::builder()
            .path(worktree_result.path.clone())
            .branch(worktree_result.branch.clone())
            .prompt(prompt);
        if let Some(cwd) = &opts.cwd {
            builder = builder.source_path(cwd.clone());
        }
        let session = builder.build();
        self.registry
            .save(&session)
            .or_raise(|| StartSessionError::SessionFailed)?;

        Ok(StartSessionOutput {
            session,
            config: self.config.clone(),
        })
    }

    /// Prune stale sessions (sessions whose worktree path no longer exists).
    pub fn prune_sessions(
        &self,
        opts: PruneSessionsOpts,
    ) -> Result<PruneSessionsOutput, PruneSessionsError> {
        // Get all sessions including stale ones
        let sessions = self
            .registry
            .list(ListOpts::new().include_stale(true))
            .or_raise(|| PruneSessionsError::PruneFailed)?;

        // Filter for stale sessions (worktree path doesn't exist)
        let stale: Vec<_> = sessions.into_iter().filter(|s| !s.path.exists()).collect();

        if stale.is_empty() {
            return Ok(PruneSessionsOutput {
                sessions: vec![],
                dry_run: opts.dry_run,
            });
        }

        // Confirmation
        if let Some(confirm) = opts.confirm {
            if !confirm(&stale) {
                bail!(PruneSessionsError::Cancelled);
            }
        }

        if opts.dry_run {
            return Ok(PruneSessionsOutput {
                sessions: stale,
                dry_run: true,
            });
        }

        // Remove stale sessions from registry and kill tmux windows
        for session in &stale {
            self.registry
                .remove(&session.id)
                .or_raise(|| PruneSessionsError::PruneFailed)?;

            // Kill tmux window if it exists
            if let Ok(Some(window)) = Window::find_by(TMUX_SESSION_ID_KEY, session.id.as_str()) {
                if let Err(e) = window.kill() {
                    tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
                }
            }
        }

        Ok(PruneSessionsOutput {
            sessions: stale,
            dry_run: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::MockGitBackend;
    use tempfile::tempdir;

    fn mock_git(repo_root: PathBuf) -> MockGitBackend {
        MockGitBackend::new(repo_root)
    }

    #[test]
    fn test_remove_session_not_found() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();
        let git = mock_git(dir.path().to_path_buf());
        let client = Client::new()
            .unwrap()
            .with_registry(registry)
            .with_backend(git);

        let result = client.remove_session("nonexistent", RemoveSessionOpts::default());
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err().as_error(),
            RemoveSessionError::NotFound(_)
        ));
    }

    #[test]
    fn test_remove_session_cancelled() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        let session = Session::builder()
            .path(dir.path())
            .branch("test")
            .prompt("test")
            .build();
        registry.save(&session).unwrap();

        let git = mock_git(dir.path().to_path_buf());
        let client = Client::new()
            .unwrap()
            .with_registry(registry)
            .with_backend(git);

        let result = client.remove_session("test", RemoveSessionOpts::default().confirm(|_| false));

        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err().as_error(),
            RemoveSessionError::Cancelled
        ));
    }

    #[test]
    fn test_remove_session_success() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        let session = Session::builder()
            .path(dir.path())
            .branch("test")
            .prompt("test session")
            .build();
        let session_id = session.id.clone();
        registry.save(&session).unwrap();

        let git = mock_git(dir.path().to_path_buf());
        let client = Client::new()
            .unwrap()
            .with_registry(registry.clone())
            .with_backend(git);

        let result = client.remove_session("test", RemoveSessionOpts::default());

        assert!(result.is_ok());
        assert!(registry.get(&session_id).unwrap().is_none());
    }

    #[test]
    fn test_remove_session_uncommitted_changes() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        let session = Session::builder()
            .path(dir.path())
            .branch("test")
            .prompt("test")
            .build();
        registry.save(&session).unwrap();

        let path = dir.path().to_path_buf();
        let git = MockGitBackend::new(path.clone()).with_uncommitted_changes(path);

        let client = Client::new()
            .unwrap()
            .with_registry(registry)
            .with_backend(git);

        let result = client.remove_session("test", RemoveSessionOpts::default());
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err().as_error(),
            RemoveSessionError::UncommittedChanges
        ));
    }

    #[test]
    fn test_remove_session_force_with_uncommitted() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        let session = Session::builder()
            .path(dir.path())
            .branch("test")
            .prompt("test")
            .build();
        let session_id = session.id.clone();
        registry.save(&session).unwrap();

        let path = dir.path().to_path_buf();
        let git = MockGitBackend::new(path.clone()).with_uncommitted_changes(path);

        let client = Client::new()
            .unwrap()
            .with_registry(registry.clone())
            .with_backend(git);

        let result = client.remove_session("test", RemoveSessionOpts::default().force(true));

        assert!(result.is_ok());
        assert!(registry.get(&session_id).unwrap().is_none());
    }

    #[test]
    fn test_prune_sessions_no_stale() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a session with an existing path (not stale)
        let session = Session::builder()
            .path(dir.path())
            .branch("test")
            .prompt("test")
            .build();
        registry.save(&session).unwrap();

        let git = mock_git(dir.path().to_path_buf());
        let client = Client::new()
            .unwrap()
            .with_registry(registry)
            .with_backend(git);

        let result = client.prune_sessions(PruneSessionsOpts::default());

        assert!(result.is_ok());
        let output = result.unwrap();
        assert!(output.sessions.is_empty());
        assert!(!output.dry_run);
    }

    #[test]
    fn test_prune_sessions_with_stale() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a session with a non-existent path (stale)
        let stale_path = dir.path().join("nonexistent");
        let session = Session::builder()
            .path(&stale_path)
            .branch("stale-branch")
            .prompt("stale session")
            .build();
        let session_id = session.id.clone();
        registry.save(&session).unwrap();

        let git = mock_git(dir.path().to_path_buf());
        let client = Client::new()
            .unwrap()
            .with_registry(registry.clone())
            .with_backend(git);

        let result = client.prune_sessions(PruneSessionsOpts::default());

        assert!(result.is_ok());
        let output = result.unwrap();
        assert_eq!(output.sessions.len(), 1);
        assert_eq!(output.sessions[0].id, session_id);
        assert!(!output.dry_run);
        // Session should be removed from registry
        assert!(registry.get(&session_id).unwrap().is_none());
    }

    #[test]
    fn test_prune_sessions_dry_run() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a stale session
        let stale_path = dir.path().join("nonexistent");
        let session = Session::builder()
            .path(&stale_path)
            .branch("stale-branch")
            .prompt("stale session")
            .build();
        let session_id = session.id.clone();
        registry.save(&session).unwrap();

        let git = mock_git(dir.path().to_path_buf());
        let client = Client::new()
            .unwrap()
            .with_registry(registry.clone())
            .with_backend(git);

        let result = client.prune_sessions(PruneSessionsOpts::default().dry_run(true));

        assert!(result.is_ok());
        let output = result.unwrap();
        assert_eq!(output.sessions.len(), 1);
        assert!(output.dry_run);
        // Session should NOT be removed from registry in dry run
        assert!(registry.get(&session_id).unwrap().is_some());
    }

    #[test]
    fn test_prune_sessions_cancelled() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a stale session
        let stale_path = dir.path().join("nonexistent");
        let session = Session::builder()
            .path(&stale_path)
            .branch("stale-branch")
            .prompt("stale session")
            .build();
        let session_id = session.id.clone();
        registry.save(&session).unwrap();

        let git = mock_git(dir.path().to_path_buf());
        let client = Client::new()
            .unwrap()
            .with_registry(registry.clone())
            .with_backend(git);

        let result =
            client.prune_sessions(PruneSessionsOpts::default().confirm(|_| false));

        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err().as_error(),
            PruneSessionsError::Cancelled
        ));
        // Session should NOT be removed from registry
        assert!(registry.get(&session_id).unwrap().is_some());
    }

    #[test]
    fn test_start_session_without_git_fails() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create client without git backend (simulating non-git directory)
        let client = Client {
            config: Config::default(),
            registry,
            git: None,
        };

        let result = client.start_session("test prompt", StartSessionOpts::default());

        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err().as_error(),
            StartSessionError::GitRequired
        ));
    }

    #[test]
    fn test_list_sessions_without_git_succeeds() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a session
        let session = Session::builder()
            .path(dir.path())
            .branch("test")
            .prompt("test")
            .build();
        registry.save(&session).unwrap();

        // Create client without git backend
        let client = Client {
            config: Config::default(),
            registry,
            git: None,
        };

        let result = client.list_sessions(ListOpts::new());

        assert!(result.is_ok());
        assert_eq!(result.unwrap().len(), 1);
    }

    #[test]
    fn test_prune_sessions_without_git_succeeds() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a stale session (path doesn't exist)
        let stale_path = dir.path().join("nonexistent");
        let session = Session::builder()
            .path(&stale_path)
            .branch("stale-branch")
            .prompt("stale session")
            .build();
        registry.save(&session).unwrap();

        // Create client without git backend
        let client = Client {
            config: Config::default(),
            registry: registry.clone(),
            git: None,
        };

        let result = client.prune_sessions(PruneSessionsOpts::default());

        assert!(result.is_ok());
        assert_eq!(result.unwrap().sessions.len(), 1);
    }

    #[test]
    fn test_remove_session_stale_without_git_succeeds() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a stale session (path doesn't exist)
        let stale_path = dir.path().join("nonexistent");
        let session = Session::builder()
            .path(&stale_path)
            .branch("stale-branch")
            .prompt("stale session")
            .build();
        let session_id = session.id.clone();
        registry.save(&session).unwrap();

        // Create client without git backend
        let client = Client {
            config: Config::default(),
            registry: registry.clone(),
            git: None,
        };

        let result = client.remove_session("stale", RemoveSessionOpts::default());

        assert!(result.is_ok());
        assert!(registry.get(&session_id).unwrap().is_none());
    }

    #[test]
    fn test_remove_session_non_stale_without_git_fails() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        // Create a non-stale session (path exists)
        let session = Session::builder()
            .path(dir.path())
            .branch("test")
            .prompt("test")
            .build();
        registry.save(&session).unwrap();

        // Create client without git backend
        let client = Client {
            config: Config::default(),
            registry,
            git: None,
        };

        let result = client.remove_session("test", RemoveSessionOpts::default());

        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err().as_error(),
            RemoveSessionError::GitRequired
        ));
    }
}
