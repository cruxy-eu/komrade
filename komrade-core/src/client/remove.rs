use crate::client::{Context, SessionConfirmFn};
use crate::prelude::*;
use komrade_tmux::Window;

#[derive(thiserror::Error, Debug)]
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

#[tracing::instrument(skip_all, fields(query))]
pub fn remove_session<C: Context>(
    ctx: &C,
    query: &str,
    opts: RemoveSessionOpts,
) -> Result<RemoveSessionOutput, RemoveSessionError> {
    // Find session
    let session = match ctx.sessions().find_one(query) {
        Ok(s) => s,
        Err(e) => match e.as_error() {
            RegistryError::NotFound(q) => bail!(RemoveSessionError::NotFound(q.clone())),
            RegistryError::Ambiguous(q, sessions) => {
                bail!(RemoveSessionError::Ambiguous(q.clone(), sessions.clone()))
            }
            _ => bail!(RemoveSessionError::WorktreeFailed),
        },
    };

    // Confirmation
    if let Some(confirm) = opts.confirm
        && !confirm(&session)
    {
        bail!(RemoveSessionError::Cancelled);
    }

    // Check worktree status and remove (skip for stale sessions)
    if !session.is_stale() {
        let git = ctx.git().or_raise(|| RemoveSessionError::GitRequired)?;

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
    ctx.sessions()
        .remove(&session.id)
        .or_raise(|| RemoveSessionError::WorktreeFailed)?;

    // Kill window if it exists
    if let Some(sw) = ctx.windows()
        && let Ok(Some(window)) = sw.find_by_session(session.id.as_str())
        && let Err(e) = window.kill()
    {
        tracing::debug!(session_id = %session.id, error = %e, "Failed to kill window");
    }

    Ok(RemoveSessionOutput { session })
}
