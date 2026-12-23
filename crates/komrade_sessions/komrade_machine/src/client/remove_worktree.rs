use crate::client::Context;
use crate::client::handed::Places;
use crate::client::remove::{guests_in, names_of};
use crate::prelude::*;
use crate::worktree_kind::WorktreeKind;
use komrade_pty::{Pty, PtyBackend};
use std::path::Path;

#[derive(thiserror::Error, Debug)]
pub enum RemoveWorktreeError {
    #[error(
        "Sessions live in the worktree: {}; end them first",
        names_of(sessions)
    )]
    SessionsInside { sessions: Vec<Session> },
    #[error("The sessions could not be read: {reason}")]
    SessionsNotLoaded { reason: String },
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
/// unless forced, and refuses a repository's own clone. Refuses, also when
/// forced, while a session that was handed a directory in it lives there.
#[tracing::instrument(skip_all, fields(path = %path.display(), force = opts.force))]
pub async fn remove_worktree<C: Context>(
    ctx: &C,
    places: Places,
    path: &Path,
    opts: RemoveWorktreeOpts,
) -> Result<(), RemoveWorktreeError> {
    if WorktreeKind::at(path) == WorktreeKind::Clone {
        bail!(RemoveWorktreeError::Clone);
    }
    let sessions = guests_in(ctx, places, path).await.map_err(|error| {
        RemoveWorktreeError::SessionsNotLoaded {
            reason: error.reason,
        }
        .raise()
    })?;
    if !sessions.is_empty() {
        bail!(RemoveWorktreeError::SessionsInside { sessions });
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
