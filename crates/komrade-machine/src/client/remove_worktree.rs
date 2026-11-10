use crate::client::Context;
use crate::prelude::*;
use crate::workspace::WorkspaceWorktree;
use komrade_pty::{Pty, PtyBackend};
use std::path::Path;

#[derive(thiserror::Error, Debug)]
pub enum RemoveWorktreeError {
    #[error("The worktree has uncommitted changes")]
    UncommittedChanges,
    #[error("The worktree has unpushed commits")]
    UnpushedCommits,
    #[error("Failed to remove the worktree: {0}")]
    WorktreeFailed(String),
    #[error("This operation requires a git repository")]
    GitRequired,
}

/// Remove the worktree at `path`, one without a session, and the shell
/// opened for it. Its branch stays. Refuses when work would be lost.
#[tracing::instrument(skip_all, fields(path = %path.display()))]
pub fn remove_worktree<C: Context>(ctx: &C, path: &Path) -> Result<(), RemoveWorktreeError> {
    let git = ctx.git().or_raise(|| RemoveWorktreeError::GitRequired)?;
    let failed = |err: komrade_git::GitError| RemoveWorktreeError::WorktreeFailed(err.to_string());

    if git.has_uncommitted_changes(path).map_err(failed)? {
        bail!(RemoveWorktreeError::UncommittedChanges);
    }
    if git.has_unpushed_commits(path).map_err(failed)? {
        bail!(RemoveWorktreeError::UnpushedCommits);
    }
    git.remove_worktree(path, false).map_err(failed)?;

    if let Some(pty_backend) = ctx.pty()
        && let Ok(pty) = pty_backend.connect(&WorkspaceWorktree::pty_name_at(path))
        && let Err(e) = pty.kill()
    {
        tracing::debug!(error = %e, "Failed to kill the worktree's shell");
    }
    Ok(())
}
