use crate::client::Context;
use crate::prelude::*;
use crate::worktree_kind::WorktreeKind;
use komrade_pty::{Pty, PtyBackend};
use std::path::Path;

#[derive(thiserror::Error, Debug)]
pub enum RemoveCloneError {
    #[error("It is not a clone: its .git is not a directory")]
    NotAClone,
    #[error("Failed to remove the clone")]
    RemoveFailed,
}

/// Remove the clone at `path`, the whole directory with its `.git`, and
/// the shell opened for it. Nothing is checked first: every branch, stash
/// and commit pushed nowhere goes with it.
#[tracing::instrument(skip_all, fields(path = %path.display()))]
pub fn remove_clone<C: Context>(ctx: &C, path: &Path) -> Result<(), RemoveCloneError> {
    if WorktreeKind::at(path) != WorktreeKind::Clone {
        bail!(RemoveCloneError::NotAClone);
    }
    std::fs::remove_dir_all(path).or_raise(|| RemoveCloneError::RemoveFailed)?;

    if let Some(pty_backend) = ctx.pty()
        && let Ok(pty) = pty_backend.connect_at(path)
        && let Err(e) = pty.kill()
    {
        tracing::debug!(error = %e, "Failed to kill the clone's shell");
    }
    Ok(())
}
