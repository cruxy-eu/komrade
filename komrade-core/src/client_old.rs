//! Komrade client for interacting with sessions.
#![allow(clippy::collapsible_if)]

use crate::ConfigResolver;
use crate::branch::BranchNameBuilder;
use crate::config::{Config, OnConflict};
use crate::git::{GitBackend, GitError, GitoxideBackend};
use crate::prelude::*;
use crate::session::{ListOpts, Registry, RegistryError, Session};
use crate::window::{SessionWindows, TMUX_SESSION_ID_KEY};
use crate::worktree::{CreateOptions, WorktreeManager};
use exn::OptionExt;
use komrade_tmux::{Tmux, TmuxBackend, TmuxError};
use std::path::PathBuf;
use std::sync::Arc;
use thiserror::Error;

// Re-export for backward compatibility
use komrade_tmux::Window;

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
        let git = Self::open_git(&config).ok();
        let tmux = Self::open_tmux(&config).ok();
        let registry = Registry::new().or_raise(|| ClientError::SessionStoreFailed)?;

        // Try to open TmuxManager (will be None if not inside tmux)

        Ok(Self {
            config,
            registry,
            git,
            tmux,
        })
    }

    fn open_git(config: &Config) -> Result<Box<dyn GitBackend>, git::GitError> {
        let backend = GitoxideBackend::open(None, config.git.clone())?;
        Ok(Box::new(backend))
    }

    fn worktrees<G>(&self) -> Result<WorktreeManager<G>, WorktreesUnavailable>
    where
        G: GitBackend,
    {
        let git = self.require_git().or_raise(|| WorktreesUnavailable)?;

        let worktrees = WorktreeManager::new(
            git,
            &self.config.worktree,
            self.config.config_dir.as_deref(),
        );

        Ok(worktrees)
    }

    fn open_tmux(config: &Config) -> std::core::Result<dyn TmuxBackend, tmux::TmuxError> {
        let backend = Tmux::open()?;
        Ok(Box::new(backend))
    }

    /// Use a custom git backend (for testing).
    pub fn with_git_backend(mut self, git: impl GitBackend + 'static) -> Self {
        self.git = Some(Box::new(git));
        self
    }

    pub fn with_tmux_backend(mut self, tmux: impl TmuxBackend + 'static) -> Self {
        self.tmux = Some(Box::new(tmux));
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
        self.git.as_deref().ok_or_raise(|| GitUnavailable)
    }

    fn require_tmux(&self) -> Result<&dyn TmuxBackend, TmuxUnavailable> {
        self.tmux.as_deref().ok_or_raise(|| TmuxUnavailable)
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
            let git = self
                .require_git()
                .or_raise(|| RemoveSessionError::GitRequired)?;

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
        if let Some(ref tmux) = self.tmux {
            if let Ok(Some(window)) = tmux.find_by_session(session.id.as_str()) {
                if let Err(e) = window.kill() {
                    tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
                }
            }
        } else {
            // Fallback to legacy Window for backward compatibility
            if let Ok(Some(window)) = Window::find_by(TMUX_SESSION_ID_KEY, session.id.as_str()) {
                if let Err(e) = window.kill() {
                    tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
                }
            }
        }

        Ok(RemoveSessionOutput { session })
    }

    /// Open an existing session by query.
    ///
    /// This will find or create a tmux window for the session.
    pub fn open_session(&self, query: &str) -> Result<OpenSessionOutput, OpenSessionError> {
        let tmux = self.tmux.as_ref().ok_or(OpenSessionError::TmuxRequired)?;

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

        // Find or create tmux window for this session
        let (window, created) = tmux
            .find_or_create_for_session(&session)
            .map_err(OpenSessionError::TmuxFailed)?;

        // If window already existed, switch to it
        if !created {
            window.open().map_err(OpenSessionError::TmuxFailed)?;
        }

        let action = if created {
            OpenSessionAction::Created
        } else {
            OpenSessionAction::Switched
        };

        Ok(OpenSessionOutput { session, action })
    }

    /// Start a new session.
    #[tracing::instrument(skip_all, fields(prompt))]
    pub fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> Result<StartSessionOutput, StartSessionError> {
        use crate::git::GitError;

        let git = self
            .require_git()
            .or_raise(|| StartSessionError::GitRequired)?;

        // TODO MOVE THIS BRANCH SHIT TO WORKTREE MANAGER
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
                            opened: false,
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

        // Open tmux window if requested and tmux is available
        if opts.open {
            let tmux = self
                .require_tmux()
                .or_raise(StartSessionError::TmuxRequired)?;

            // Find or create tmux window for this session
            let (window, created) = tmux
                .find_or_create_for_session(&session)
                .map_err(OpenSessionError::TmuxFailed)?;

            // If window already existed, switch to it
            if !created {
                window.open().map_err(OpenSessionError::TmuxFailed)?;
            }
            .or_raise(StartSessionError::OpenWindowFailed)
        }
        // let opened = if opts.open {
        //     if let Some(ref tmux) = self.tmux {
        //         match tmux.create_for_session(&session) {
        //             Ok(_window) => true,
        //             Err(e) => {
        //                 tracing::debug!(
        //                     session_id = %session.id,
        //                     error = %e,
        //                     "Failed to create tmux window for session"
        //                 );
        //                 false
        //             }
        //         }
        //     } else {
        //         false
        //     }
        // } else {
        //     false
        // };

        Ok(StartSessionOutput { session, opened })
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
            if let Some(ref tmux) = self.tmux {
                if let Ok(Some(window)) = tmux.find_by_session(session.id.as_str()) {
                    if let Err(e) = window.kill() {
                        tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
                    }
                }
            } else {
                // Fallback to legacy Window for backward compatibility
                if let Ok(Some(window)) = Window::find_by(TMUX_SESSION_ID_KEY, session.id.as_str())
                {
                    if let Err(e) = window.kill() {
                        tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
                    }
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
            .with_git_backend(git)
            .with_tmux_manager(None);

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
            .with_git_backend(git)
            .with_tmux_manager(None);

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
            .with_git_backend(git)
            .with_tmux_manager(None);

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
            .with_git_backend(git)
            .with_tmux_manager(None);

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
            .with_git_backend(git)
            .with_tmux_manager(None);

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
            .with_git_backend(git)
            .with_tmux_manager(None);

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
            .with_git_backend(git)
            .with_tmux_manager(None);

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
            .with_git_backend(git)
            .with_tmux_manager(None);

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
            .with_git_backend(git)
            .with_tmux_manager(None);

        let result = client.prune_sessions(PruneSessionsOpts::default().confirm(|_| false));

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
            tmux: None,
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
            tmux: None,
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
            tmux: None,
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
            tmux: None,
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
            tmux: None,
        };

        let result = client.remove_session("test", RemoveSessionOpts::default());

        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err().as_error(),
            RemoveSessionError::GitRequired
        ));
    }

    #[test]
    fn test_open_session_without_tmux_fails() {
        let dir = tempdir().unwrap();
        let registry = Registry::with_path(dir.path().to_path_buf()).unwrap();

        let session = Session::builder()
            .path(dir.path())
            .branch("test")
            .prompt("test")
            .build();
        registry.save(&session).unwrap();

        let client = Client {
            config: Config::default(),
            registry,
            git: None,
            tmux: None,
        };

        let result = client.open_session("test");
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err().as_error(),
            OpenSessionError::NotInsideTmux
        ));
    }

    #[test]
    fn test_start_session_opts_open_default() {
        let opts = StartSessionOpts::default();
        assert!(opts.open);
    }

    #[test]
    fn test_start_session_opts_open_false() {
        let opts = StartSessionOpts::default().open(false);
        assert!(!opts.open);
    }
}
