//! Komrade client for interacting with sessions.

use crate::ConfigResolver;
use crate::branch::BranchNameBuilder;
use crate::config::{Config, ConfigError, OnConflict};
use crate::git::{GitBackend, GitError, GitoxideBackend};
use crate::session::{ListOpts, Registry, RegistryError, Session};
use crate::worktree::{CreateOptions, Worktree, WorktreeError, WorktreeManager, expand_path};
use std::path::{Path, PathBuf};
use thiserror::Error;

// ============================================================================
// Remove Session
// ============================================================================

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
pub enum StartSessionError {
    #[error("Failed to load config: {0}")]
    Config(#[from] ConfigError),
    #[error("{0}")]
    Git(String),
    #[error("{0}")]
    Worktree(String),
    #[error(transparent)]
    Registry(#[from] RegistryError),
    #[error("Branch '{0}' already exists")]
    BranchConflict(String),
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
    pub config_path: Option<PathBuf>,
    pub cwd: Option<PathBuf>,
}

impl StartSessionOpts {
    pub fn branch(mut self, branch: impl Into<String>) -> Self {
        self.branch = Some(branch.into());
        self
    }

    pub fn config_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.config_path = Some(path.into());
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

/// Factory for creating GitBackend instances.
pub type GitFactory = Box<dyn Fn(&Path) -> Result<Box<dyn GitBackend>, GitError>>;

/// Client for komrade operations.
pub struct Client {
    registry: Registry,
    git_factory: Option<GitFactory>,
}

impl Client {
    /// Create a new client with the default registry.
    pub fn new() -> Result<Self, RegistryError> {
        Ok(Self {
            registry: Registry::new()?,
            git_factory: None,
        })
    }

    /// Use a custom registry (for testing).
    pub fn with_registry(mut self, registry: Registry) -> Self {
        self.registry = registry;
        self
    }

    /// Use a custom git backend factory (for testing).
    pub fn with_git_factory(mut self, factory: GitFactory) -> Self {
        self.git_factory = Some(factory);
        self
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
            let worktree = self.open_worktree(&session.path)?;

            if !opts.force && worktree.has_uncommitted_changes()? {
                return Err(RemoveSessionError::UncommittedChanges);
            }

            if !opts.force && worktree.has_unpushed_commits()? {
                return Err(RemoveSessionError::UnpushedCommits);
            }

            worktree.remove(opts.force)?;
        }

        // Remove from registry
        self.registry.remove(&session.id)?;

        Ok(RemoveSessionOutput { session })
    }

    /// Start a new session.
    pub fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> Result<StartSessionOutput, StartSessionError> {
        let config = ConfigResolver::load(opts.config_path)?;

        // Build branch name
        let (mut branch_name, mut dir_name) = if let Some(branch) = opts.branch.clone() {
            let dir = branch.replace('/', "-");
            (branch, dir)
        } else {
            let mut builder = BranchNameBuilder::new(&config.branch);
            builder.parse_input(prompt);
            (builder.build(), builder.worktree_dir_name())
        };

        // Open git repo
        let git = self.open_git_repo(&config)?;
        let current_branch = git.current_branch().ok();

        // Handle branch conflicts
        if git.branch_exists(&branch_name)? {
            match config.branch.on_conflict {
                OnConflict::Error => {
                    return Err(StartSessionError::BranchConflict(branch_name));
                }
                OnConflict::Reuse => {
                    let sessions = self.registry.list(ListOpts::new())?;
                    if let Some(existing) = sessions.iter().find(|s| s.branch == branch_name) {
                        return Ok(StartSessionOutput {
                            session: existing.clone(),
                            config,
                        });
                    }
                }
                OnConflict::Suffix => {
                    let base_branch = branch_name.clone();
                    let base_dir = dir_name.clone();
                    let mut suffix = 2;
                    while git.branch_exists(&branch_name)? {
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
        let worktree_manager =
            WorktreeManager::new(git, &config.worktree, config.config_dir.as_deref());
        let worktree_result = worktree_manager.create(
            &branch_name,
            &dir_name,
            CreateOptions {
                current_worktree: opts.cwd.as_deref(),
                source_branch: current_branch.as_deref(),
            },
        )?;

        // Save session
        let session = Session::builder()
            .path(worktree_result.path.clone())
            .branch(worktree_result.branch.clone())
            .prompt(prompt)
            .build();
        self.registry.save(&session)?;

        Ok(StartSessionOutput { session, config })
    }

    fn open_git_repo(&self, config: &Config) -> Result<Box<dyn GitBackend>, GitError> {
        if let Some(ref factory) = self.git_factory {
            let path = match (&config.worktree.repo, &config.config_dir) {
                (Some(repo_path), Some(config_dir)) => expand_path(repo_path, config_dir),
                _ => std::env::current_dir().map_err(|e| GitError::Other(e.to_string()))?,
            };
            return factory(&path);
        }

        let git: Box<dyn GitBackend> = match (&config.worktree.repo, &config.config_dir) {
            (Some(repo_path), Some(config_dir)) => {
                let resolved = expand_path(repo_path, config_dir);
                Box::new(GitoxideBackend::open(&resolved)?)
            }
            _ => Box::new(GitoxideBackend::open_current_dir()?),
        };
        Ok(git)
    }

    fn open_worktree(&self, path: &Path) -> Result<Worktree, GitError> {
        if let Some(ref factory) = self.git_factory {
            let backend = factory(path)?;
            return Ok(Worktree::with_backend(path, backend));
        }
        Worktree::new(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::MockGitBackend;
    use tempfile::tempdir;

    fn mock_git_factory(repo_root: PathBuf) -> GitFactory {
        Box::new(move |_path: &Path| {
            Ok(Box::new(MockGitBackend::new(repo_root.clone())) as Box<dyn GitBackend>)
        })
    }

    #[test]
    fn test_remove_session_not_found() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();
        let client = Client::new().unwrap().with_registry(registry);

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

        let client = Client::new()
            .unwrap()
            .with_registry(registry)
            .with_git_factory(mock_git_factory(dir.path().to_path_buf()));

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

        let client = Client::new()
            .unwrap()
            .with_registry(registry.clone())
            .with_git_factory(mock_git_factory(dir.path().to_path_buf()));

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
        let factory: GitFactory = Box::new(move |_p: &Path| {
            Ok(
                Box::new(MockGitBackend::new(path.clone()).with_uncommitted_changes(path.clone()))
                    as Box<dyn GitBackend>,
            )
        });

        let client = Client::new()
            .unwrap()
            .with_registry(registry)
            .with_git_factory(factory);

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
        let factory: GitFactory = Box::new(move |_p: &Path| {
            Ok(
                Box::new(MockGitBackend::new(path.clone()).with_uncommitted_changes(path.clone()))
                    as Box<dyn GitBackend>,
            )
        });

        let client = Client::new()
            .unwrap()
            .with_registry(registry.clone())
            .with_git_factory(factory);

        let result = client.remove_session("test", RemoveSessionOpts::default().force(true));

        assert!(result.is_ok());
        assert!(registry.get(&session_id).unwrap().is_none());
    }
}
