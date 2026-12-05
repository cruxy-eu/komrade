use crate::client::Context;
use crate::prelude::*;
use crate::worktree_kind::WorktreeKind;
use komrade_pty::{Pty, PtyBackend};
use std::path::Path;

#[derive(thiserror::Error, Debug)]
pub enum RemoveWorktreeError {
    #[error("The worktree has uncommitted changes")]
    UncommittedChanges,
    #[error("The worktree has unpushed commits")]
    UnpushedCommits,
    #[error("It is a clone, not a worktree: remove it with remove_clone, D in the picker")]
    Clone,
    #[error("Failed to remove the worktree: {0}")]
    WorktreeFailed(String),
    #[error("This operation requires a git repository")]
    GitRequired,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RemoveWorktreeOpts {
    /// Remove it even when work would be lost: uncommitted changes and
    /// commits pushed nowhere go with it.
    pub force: bool,
}

impl RemoveWorktreeOpts {
    pub fn force(mut self, force: bool) -> Self {
        self.force = force;
        self
    }
}

/// Remove the worktree at `path`, one without a session, and the shell
/// opened for it. Its branch stays. Refuses when work would be lost,
/// unless forced, and refuses a repository's own clone.
#[tracing::instrument(skip_all, fields(path = %path.display(), force = opts.force))]
pub fn remove_worktree<C: Context>(
    ctx: &C,
    path: &Path,
    opts: RemoveWorktreeOpts,
) -> Result<(), RemoveWorktreeError> {
    if WorktreeKind::at(path) == WorktreeKind::Clone {
        bail!(RemoveWorktreeError::Clone);
    }
    let git = ctx.git().or_raise(|| RemoveWorktreeError::GitRequired)?;
    let failed = |err: komrade_git::GitError| RemoveWorktreeError::WorktreeFailed(err.to_string());

    if !opts.force {
        if git.has_uncommitted_changes(path).map_err(failed)? {
            bail!(RemoveWorktreeError::UncommittedChanges);
        }
        if git.has_unpushed_commits(path).map_err(failed)? {
            bail!(RemoveWorktreeError::UnpushedCommits);
        }
    }
    git.remove_worktree(path, opts.force).map_err(failed)?;

    if let Some(pty_backend) = ctx.pty()
        && let Ok(pty) = pty_backend.connect_at(path)
        && let Err(e) = pty.kill()
    {
        tracing::debug!(error = %e, "Failed to kill the worktree's shell");
    }
    Ok(())
}
