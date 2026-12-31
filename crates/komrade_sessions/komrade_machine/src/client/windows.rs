//! Windows inside a session: a command per window, running or finished.
//!
//! This is how an owner (the orchestrator) runs a phase's command in a
//! session's worktree and later reads whether it still runs or how it ended.
//! It leaves with the orchestrator, in step D6.

use komrade_pty::{ConnectError, Pty, PtyBackend, PtyWindow, WindowError};
use komrade_session::Session;

use crate::client::Context;
use crate::terminals::pty_name;

#[derive(thiserror::Error, Debug)]
pub enum SessionWindowError {
    #[error("no PTY backend available")]
    PtyUnavailable,
    #[error("the session could not be started again: {reason}")]
    RestartFailed { reason: String },
    #[error("the window operation failed: {reason}")]
    Failed { reason: String },
    /// The window may be open and run its command, be closed, or have its new name.
    #[error("whether the window operation was done is not known: {reason}")]
    NotKnown { reason: String },
}

fn failed(error: impl ToString) -> SessionWindowError {
    SessionWindowError::Failed {
        reason: error.to_string(),
    }
}

/// Why a window was not changed, or may have been.
fn not_changed(error: &WindowError) -> SessionWindowError {
    match error {
        WindowError::NotKnown { reason } => SessionWindowError::NotKnown {
            reason: reason.clone(),
        },
        WindowError::Unsupported | WindowError::NotFound(_) | WindowError::Failed => failed(error),
    }
}

/// Whether the tmux session is not there. When tmux could not be asked, it may well be.
fn is_gone(error: &ConnectError) -> bool {
    match error {
        ConnectError::NotFound => true,
        ConnectError::NotListed { .. } | ConnectError::NotInstalled { .. } => false,
    }
}

/// The session's windows; empty if its tmux session is gone.
pub(in crate::client) fn windows<C: Context>(
    ctx: &C,
    session: &Session,
) -> Result<Vec<PtyWindow>, SessionWindowError> {
    let backend = ctx.pty().ok_or(SessionWindowError::PtyUnavailable)?;
    match backend.connect(&pty_name(&session.terminal())) {
        Ok(pty) => pty.windows().map_err(failed),
        Err(error) if is_gone(&error) => Ok(Vec::new()),
        Err(error) => Err(failed(error)),
    }
}

/// Run `cmd` in a new window called `window` in the session's worktree,
/// restarting the session's tmux session first if it is gone.
pub(in crate::client) fn run<C: Context>(
    ctx: &C,
    session: &Session,
    window: &str,
    cmd: &str,
) -> Result<(), SessionWindowError> {
    let backend = ctx.pty().ok_or(SessionWindowError::PtyUnavailable)?;
    let name = pty_name(&session.terminal());
    let pty = match backend.connect(&name) {
        Ok(pty) => pty,
        Err(error) if !is_gone(&error) => return Err(failed(error)),
        Err(_) => backend.spawn_shell(&name, &session.path).map_err(|error| {
            SessionWindowError::RestartFailed {
                reason: error.to_string(),
            }
        })?,
    };
    pty.run_window(window, cmd, &session.path)
        .map_err(|error| not_changed(&error))
}

/// Kill the window called `window`, ending its command.
pub(in crate::client) fn kill<C: Context>(
    ctx: &C,
    session: &Session,
    window: &str,
) -> Result<(), SessionWindowError> {
    connect(ctx, session)?
        .kill_window(window)
        .map_err(|error| not_changed(&error))
}

/// Rename the window called `window` to `to`.
pub(in crate::client) fn rename<C: Context>(
    ctx: &C,
    session: &Session,
    window: &str,
    to: &str,
) -> Result<(), SessionWindowError> {
    connect(ctx, session)?
        .rename_window(window, to)
        .map_err(|error| not_changed(&error))
}

fn connect<C: Context>(
    ctx: &C,
    session: &Session,
) -> Result<<C::Pty as PtyBackend>::Pty, SessionWindowError> {
    let backend = ctx.pty().ok_or(SessionWindowError::PtyUnavailable)?;
    backend
        .connect(&pty_name(&session.terminal()))
        .map_err(failed)
}
