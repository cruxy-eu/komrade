use crate::window::{get_window_option, list_windows, set_window_option, TmuxError};
use komrade_core::store::{Session, Store, StoreError};
use std::path::PathBuf;

/// Tmux window option keys for storing komrade metadata
const OPT_REPO: &str = "@komrade_repo";
const OPT_BRANCH: &str = "@komrade_branch";
const OPT_WORKTREE: &str = "@komrade_worktree";

/// Store implementation that uses tmux window options
///
/// Stores session metadata in tmux window options:
/// - `@komrade_repo`: Path to the main git repository
/// - `@komrade_branch`: Branch name for the worktree
/// - `@komrade_worktree`: Path to the worktree directory
///
/// The tmux windows themselves are the source of truth - no separate
/// persistence is needed. The GUI can query tmux directly for a cross-project view.
#[derive(Debug, Default)]
pub struct TmuxStore;

impl TmuxStore {
    pub fn new() -> Self {
        Self
    }

    /// Store metadata for a session in the tmux window options
    pub fn store_metadata(
        window_id: &str,
        repo_path: &str,
        branch: &str,
        worktree_path: &str,
    ) -> Result<(), TmuxError> {
        set_window_option(window_id, OPT_REPO, repo_path)?;
        set_window_option(window_id, OPT_BRANCH, branch)?;
        set_window_option(window_id, OPT_WORKTREE, worktree_path)?;
        Ok(())
    }
}

impl Store for TmuxStore {
    async fn save(&self, session: &Session) -> Result<(), StoreError> {
        Self::store_metadata(
            &session.id,
            &session.repo_path.display().to_string(),
            &session.branch,
            &session.worktree_path.display().to_string(),
        )
        .map_err(|e| StoreError::SaveError(e.to_string()))
    }

    async fn list(&self) -> Result<Vec<Session>, StoreError> {
        let windows = list_windows().map_err(|e| StoreError::ListError(e.to_string()))?;

        let mut sessions = Vec::new();

        for window_id in windows {
            // Only include windows that have komrade metadata
            let repo = match get_window_option(&window_id, OPT_REPO)
                .map_err(|e| StoreError::ListError(e.to_string()))?
            {
                Some(r) if !r.is_empty() => r,
                _ => continue, // Not a komrade-managed window
            };

            let branch = match get_window_option(&window_id, OPT_BRANCH)
                .map_err(|e| StoreError::ListError(e.to_string()))?
            {
                Some(b) if !b.is_empty() => b,
                _ => continue,
            };

            let worktree = match get_window_option(&window_id, OPT_WORKTREE)
                .map_err(|e| StoreError::ListError(e.to_string()))?
            {
                Some(w) if !w.is_empty() => w,
                _ => continue,
            };

            sessions.push(Session::new(
                window_id,
                PathBuf::from(repo),
                PathBuf::from(worktree),
                branch,
            ));
        }

        Ok(sessions)
    }

    async fn remove(&self, id: &str) -> Result<(), StoreError> {
        // Clear the komrade metadata from the window
        // We set empty strings to effectively "remove" the options
        set_window_option(id, OPT_REPO, "")
            .map_err(|e| StoreError::RemoveError(e.to_string()))?;
        set_window_option(id, OPT_BRANCH, "")
            .map_err(|e| StoreError::RemoveError(e.to_string()))?;
        set_window_option(id, OPT_WORKTREE, "")
            .map_err(|e| StoreError::RemoveError(e.to_string()))?;
        Ok(())
    }
}
