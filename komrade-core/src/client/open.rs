//! Open an existing session.

use crate::client::Context;
use crate::prelude::*;
use crate::window::{FindOrCreateResult, WindowPtyExt};
use komrade_pty::{Pty, PtyBackend};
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
    #[error("No PTY backend available")]
    PtyUnavailable,
    #[error("Failed to create window")]
    CreateWindowFailed,
    #[error("Failed to select window")]
    SelectWindowFailed,
    #[error("Failed to attach PTY to window")]
    AttachPtyFailed,
}

#[derive(Debug)]
pub struct OpenSessionOutput {
    pub session: Session,
    pub action: OpenSessionAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenSessionAction {
    OpenedWindow,
    CreatedWindow,
    AttachedPty,
}

pub(in crate::client) fn open_session<C: Context>(
    ctx: &C,
    query: &str,
    _opts: OpenSessionOpts,
) -> Result<OpenSessionOutput, OpenSessionError> {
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

    // If tmux available, find or create a window
    if let Some(windows) = ctx.windows() {
        let action = match windows
            .find_or_create_for_session(&session)
            .or_raise(|| OpenSessionError::CreateWindowFailed)?
        {
            FindOrCreateResult::Created(window) => {
                let pty = find_pty(ctx, &session)?;
                window
                    .attach_pty(&pty)
                    .or_raise(|| OpenSessionError::AttachPtyFailed)?;
                window
                    .select()
                    .or_raise(|| OpenSessionError::SelectWindowFailed)?;
                OpenSessionAction::CreatedWindow
            }
            FindOrCreateResult::Found(window) => {
                window
                    .select()
                    .or_raise(|| OpenSessionError::SelectWindowFailed)?;
                OpenSessionAction::OpenedWindow
            }
        };

        return Ok(OpenSessionOutput { session, action });
    }

    // No tmux — attach PTY directly
    let pty = find_pty(ctx, &session)?;
    pty.attach()
        .or_raise(|| OpenSessionError::AttachPtyFailed)?;

    Ok(OpenSessionOutput {
        session,
        action: OpenSessionAction::AttachedPty,
    })
}

fn find_pty<C: Context>(
    ctx: &C,
    session: &Session,
) -> Result<<C::Pty as PtyBackend>::Pty, OpenSessionError> {
    let backend = ctx.pty().ok_or_raise(|| OpenSessionError::PtyUnavailable)?;
    backend
        .connect(&session.pty_socket())
        .or_raise(|| OpenSessionError::AttachPtyFailed)
}
