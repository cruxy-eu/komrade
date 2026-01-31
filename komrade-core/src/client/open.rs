//! Module for opening sessions.
//! One should not use this module directly, but call the Client's open_session method.

use crate::prelude::*;

#[derive(Debug, Default)]
pub struct OpenSessionOpts {
    // Nothing yet...
}

#[derive(thiserror::Error, Debug)]
pub enum OpenSessionError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Multiple sessions match '{0}'")]
    Ambiguous(String, Vec<Session>),
    #[error("Session is stale (worktree no longer exists)")]
    Stale(Session),
    #[error("Not inside a tmux session")]
    NotInsideTmux,
    #[error("Failed to interact with tmux")]
    TmuxFailed(#[from] TmuxError),
}

#[derive(Debug)]
pub struct OpenSessionOutput {
    pub session: Session,
    pub action: OpenSessionAction,
}

/// Whether the session window was newly created or switched to an existing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenSessionAction {
    /// Switched to an existing tmux window
    Switched,
    /// Created a new tmux window
    Created,
}

#[tracing::instrument(skip_all)]
pub(in crate::client) fn open_session<C: Context>(
    context: &C,
    query: &str,
    opts: OpenSessionOpts,
) -> Result<OpenSessionOutput, OpenSessionError> {
    let tmux = context.tmux().or_raise(OpenSessionError::TmuxRequired)?;
    let sessions = context.sessions();

    // Find session
    let session = match sessions.find_one(query) {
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
