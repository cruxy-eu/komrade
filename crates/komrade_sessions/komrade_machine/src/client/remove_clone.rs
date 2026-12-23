use crate::client::Context;
use crate::client::handed::Places;
use crate::client::remove::{guests_in, names_of};
use crate::prelude::*;
use crate::worktree_kind::WorktreeKind;
use komrade_pty::{Pty, PtyBackend};
use std::path::Path;

#[derive(thiserror::Error, Debug)]
pub enum RemoveCloneError {
    #[error("Sessions live in the clone: {}; end them first", names_of(sessions))]
    SessionsInside { sessions: Vec<Session> },
    #[error("The sessions could not be read: {reason}")]
    SessionsNotLoaded { reason: String },
    #[error("It is not a clone: its .git is not a directory")]
    NotAClone,
    #[error("Failed to remove the clone")]
    RemoveFailed,
}

/// Remove the clone at `path`, the whole directory with its `.git`, and
/// the shell opened for it. Nothing is checked first: every branch, stash
/// and commit pushed nowhere goes with it. It is refused only while a session
/// that was handed a directory in it lives there.
#[tracing::instrument(skip_all, fields(path = %path.display()))]
pub async fn remove_clone<C: Context>(
    ctx: &C,
    places: Places,
    path: &Path,
) -> Result<(), RemoveCloneError> {
    if WorktreeKind::at(path) != WorktreeKind::Clone {
        bail!(RemoveCloneError::NotAClone);
    }
    let sessions = guests_in(ctx, places, path).await.map_err(|error| {
        RemoveCloneError::SessionsNotLoaded {
            reason: error.reason,
        }
        .raise()
    })?;
    if !sessions.is_empty() {
        bail!(RemoveCloneError::SessionsInside { sessions });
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
