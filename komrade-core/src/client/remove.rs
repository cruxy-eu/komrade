use crate::{client::SessionConfirmFn, prelude::*};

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
    context
        .sessions()
        .remove(&session.id)
        .or_raise(|| RemoveSessionError::WorktreeFailed)?;

    // Kill tmux window
    // let window_kill: bool = {
    //     match context.tmux() {
    //         Ok(tmux) => {
    //             if let Ok(Some(window)) = tmux.find_by_session(session.id.as_str()) {
    //                 if Ok(()) = window.kill() {
    //                     false
    //                 } else {
    //                     tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
    //                 }
    //             }
    //             false
    //         }
    //         Err(e) => {
    //             tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
    //             false
    //         }
    //     }
    // }

    Ok(RemoveSessionOutput { session })
}
