//! Komrade client for interacting with sessions.

use crate::ConfigResolver;
use crate::branch::BranchNameBuilder;
use crate::config::{Config, ConfigError, OnConflict};
use crate::git::{GitBackend, GitError, GitoxideBackend};
use crate::session::{ListOpts, Registry, RegistryError, Session};
use crate::worktree::{CreateOptions, WorktreeError, WorktreeManager};
use std::path::PathBuf;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ClientError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Registry(#[from] RegistryError),
    #[error(transparent)]
    Git(#[from] GitError),
}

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
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Registry(#[from] RegistryError),
}

#[derive(Default)]
pub struct RemoveSessionOpts {
    pub force: bool,
    pub confirm: Option<Box<dyn FnOnce(&Session) -> bool>>,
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

pub struct RemoveSessionOutput {
    pub session: Session,
}

#[derive(Error, Debug)]
pub enum PruneSessionsError {
    #[error("Pruning cancelled")]
    Cancelled,
    #[error(transparent)]
    Registry(#[from] RegistryError),
}

#[derive(Default)]
pub struct PruneSessionsOpts {
    pub dry_run: bool,
    pub confirm: Option<Box<dyn FnOnce(&[Session]) -> bool>>,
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

pub struct PruneSessionsOutput {
    pub sessions: Vec<Session>,
    pub dry_run: bool,
}

#[derive(Error, Debug)]
pub enum StartSessionError {
    #[error("{0}")]
    Git(String),
    #[error("{0}")]
    Worktree(String),
    #[error(transparent)]
    Registry(#[from] RegistryError),
    #[error("Branch '{0}' already exists")]
    BranchConflict(String),
}

#[derive(Error, Debug)]
pub enum OpenSessionError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Multiple sessions match '{0}'")]
    Ambiguous(String, Vec<Session>),
    #[error("Session is stale (worktree no longer exists)")]
    Stale(Session),
    #[error(transparent)]
    Registry(#[from] RegistryError),
}

pub struct OpenSessionOutput {
    pub session: Session,
    pub config: Config,
}

impl From<GitError> for StartSessionError {
    fn from(e: GitError) -> Self {
        match e {
            GitError::BranchExists(name) => StartSessionError::BranchConflict(name),
            other => StartSessionError::Git(other.to_string()),
        }
    }
}

impl From<WorktreeError> for StartSessionError {
    fn from(e: WorktreeError) -> Self {
        match e {
            WorktreeError::GitError(GitError::BranchExists(name)) => {
                StartSessionError::BranchConflict(name)
            }
            other => StartSessionError::Worktree(other.to_string()),
        }
    }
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

pub struct StartSessionOutput {
    pub session: Session,
    pub config: Config,
}

/// Client for komrade operations.
pub struct Client {
    config: Config,
    registry: Registry,
    git: Box<dyn GitBackend>,
}

impl Client {
    /// Create a new client with the default config.
    pub fn new() -> Result<Self, ClientError> {
        Self::from_config(ConfigResolver::load(None)?)
    }

    /// Create a client from a config file path.
    pub fn from_config_path(path: impl Into<PathBuf>) -> Result<Self, ClientError> {
        Self::from_config(ConfigResolver::load(Some(path.into()))?)
    }

    /// Create a client from a config.
    pub fn from_config(config: Config) -> Result<Self, ClientError> {
        let git = Self::open_git(&config)?;
        Ok(Self {
            config,
            registry: Registry::new()?,
            git,
        })
    }

    fn open_git(config: &Config) -> Result<Box<dyn GitBackend>, GitError> {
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
    pub fn with_backend(mut self, git: Box<dyn GitBackend>) -> Self {
        self.git = git;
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

    /// List sessions.
    pub fn list_sessions(&self, opts: ListOpts) -> Result<Vec<Session>, RegistryError> {
        self.registry.list(opts)
    }

    /// Remove a session by query.
    pub fn remove_session(
        &self,
        query: &str,
        opts: RemoveSessionOpts,
    ) -> Result<RemoveSessionOutput, RemoveSessionError> {
        // Find session
        let session = self.registry.find_one(query).map_err(|e| match e {
            RegistryError::NotFound(q) => RemoveSessionError::NotFound(q),
            RegistryError::Ambiguous(q, sessions) => RemoveSessionError::Ambiguous(q, sessions),
            other => RemoveSessionError::Registry(other),
        })?;

        // Confirmation
        if let Some(confirm) = opts.confirm {
            if !confirm(&session) {
                return Err(RemoveSessionError::Cancelled);
            }
        }

        // Check worktree status and remove (skip for stale sessions)
        if !session.is_stale() {
            if !opts.force && self.git.has_uncommitted_changes(&session.path)? {
                return Err(RemoveSessionError::UncommittedChanges);
            }

            if !opts.force && self.git.has_unpushed_commits(&session.path)? {
                return Err(RemoveSessionError::UnpushedCommits);
            }

            self.git.remove_worktree(&session.path, opts.force)?;
        }

        // Remove from registry
        self.registry.remove(&session.id)?;

        Ok(RemoveSessionOutput { session })
    }

    /// Open an existing session by query.
    pub fn open_session(&self, query: &str) -> Result<OpenSessionOutput, OpenSessionError> {
        // Find session
        let session = self.registry.find_one(query).map_err(|e| match e {
            RegistryError::NotFound(q) => OpenSessionError::NotFound(q),
            RegistryError::Ambiguous(q, sessions) => OpenSessionError::Ambiguous(q, sessions),
            other => OpenSessionError::Registry(other),
        })?;

        // Check if stale
        if session.is_stale() {
            return Err(OpenSessionError::Stale(session));
        }

        Ok(OpenSessionOutput {
            session,
            config: self.config.clone(),
        })
    }

    /// Start a new session.
    #[tracing::instrument(skip_all, fields(prompt))]
    pub fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> Result<StartSessionOutput, StartSessionError> {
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

        let current_branch = self.git.current_branch().ok();

        // Handle branch conflicts
        // When branch is auto-generated (not explicit), always use suffix to find unique name
        // When branch is explicitly specified, use the configured on_conflict behavior
        if self.git.branch_exists(&branch_name)? {
            let conflict_strategy = if explicit_branch {
                self.config.branch.on_conflict.clone()
            } else {
                OnConflict::Suffix
            };

            match conflict_strategy {
                OnConflict::Error => {
                    return Err(StartSessionError::BranchConflict(branch_name));
                }
                OnConflict::Reuse => {
                    let sessions = self.registry.list(ListOpts::new())?;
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
                    while self.git.branch_exists(&branch_name)? {
                        branch_name = format!("{}-{}", base_branch, suffix);
                        dir_name = format!("{}-{}", base_dir, suffix);
                        suffix += 1;
                        if suffix > 100 {
                            return Err(StartSessionError::BranchConflict(format!(
                                "{} (too many conflicts)",
                                base_branch
                            )));
                        }
                    }
                }
            }
        }

        // Create worktree
        let worktree_manager = WorktreeManager::new(
            &self.git,
            &self.config.worktree,
            self.config.config_dir.as_deref(),
        );
        let worktree_result = worktree_manager.create(
            &branch_name,
            &dir_name,
            CreateOptions {
                current_worktree: opts.cwd.as_deref(),
                source_branch: current_branch.as_deref(),
            },
        )?;

        // Save session
        let mut builder = Session::builder()
            .path(worktree_result.path.clone())
            .branch(worktree_result.branch.clone())
            .prompt(prompt);
        if let Some(cwd) = &opts.cwd {
            builder = builder.source_path(cwd.clone());
        }
        let session = builder.build();
        self.registry.save(&session)?;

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
        let sessions = self.registry.list(ListOpts::new().include_stale(true))?;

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
                return Err(PruneSessionsError::Cancelled);
            }
        }

        if opts.dry_run {
            return Ok(PruneSessionsOutput {
                sessions: stale,
                dry_run: true,
            });
        }

        // Remove stale sessions from registry
        for session in &stale {
            self.registry.remove(&session.id)?;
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

    fn mock_git(repo_root: PathBuf) -> Box<dyn GitBackend> {
        Box::new(MockGitBackend::new(repo_root))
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
        assert!(matches!(result, Err(RemoveSessionError::NotFound(_))));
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

        assert!(matches!(result, Err(RemoveSessionError::Cancelled)));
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
        let git: Box<dyn GitBackend> =
            Box::new(MockGitBackend::new(path.clone()).with_uncommitted_changes(path));

        let client = Client::new()
            .unwrap()
            .with_registry(registry)
            .with_backend(git);

        let result = client.remove_session("test", RemoveSessionOpts::default());
        assert!(matches!(
            result,
            Err(RemoveSessionError::UncommittedChanges)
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
        let git: Box<dyn GitBackend> =
            Box::new(MockGitBackend::new(path.clone()).with_uncommitted_changes(path));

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

        assert!(matches!(result, Err(PruneSessionsError::Cancelled)));
        // Session should NOT be removed from registry
        assert!(registry.get(&session_id).unwrap().is_some());
    }
}
