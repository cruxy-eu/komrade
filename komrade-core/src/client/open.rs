//! Open an existing session.

use crate::client::Context;
use crate::prelude::*;
use komrade_tmux::Window;

#[derive(Debug, Default)]
pub struct OpenSessionOpts {}

#[derive(thiserror::Error, Debug)]
pub enum OpenSessionError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Multiple sessions match '{0}'")]
    Ambiguous(String, Vec<Session>),
    #[error("Session is stale (worktree no longer exists)")]
    Stale(Session),
    #[error("No window manager available")]
    WindowsUnavailable,
    #[error("Failed to create window")]
    CreateWindowFailed,
    #[error("Failed to select window")]
    SelectWindowFailed,
}

#[derive(Debug)]
pub struct OpenSessionOutput {
    pub session: Session,
    pub action: OpenSessionAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenSessionAction {
    Switched,
    Created,
}

pub(in crate::client) fn open_session<C: Context>(
    ctx: &C,
    query: &str,
    _opts: OpenSessionOpts,
) -> Result<OpenSessionOutput, OpenSessionError> {
    let windows = ctx
        .windows()
        .ok_or_raise(|| OpenSessionError::WindowsUnavailable)?;

    // Find session
    let session = match ctx.sessions().find_one(query) {
        Ok(s) => s,
        Err(e) => match e.as_error() {
            RegistryError::NotFound(q) => bail!(OpenSessionError::NotFound(q.clone())),
            RegistryError::Ambiguous(q, sessions) => {
                bail!(OpenSessionError::Ambiguous(q.clone(), sessions.clone()))
            }
            _ => bail!(OpenSessionError::NotFound(query.to_string())),
        },
    };

    // Check if stale
    if session.is_stale() {
        bail!(OpenSessionError::Stale(session));
    }

    // Find or create window
    let (window, created) = windows
        .find_or_create_for_session(&session)
        .or_raise(|| OpenSessionError::CreateWindowFailed)?;

    // If window already existed, switch to it
    if !created {
        window
            .select()
            .or_raise(|| OpenSessionError::SelectWindowFailed)?;
    }

    let action = if created {
        OpenSessionAction::Created
    } else {
        OpenSessionAction::Switched
    };

    Ok(OpenSessionOutput { session, action })
}
