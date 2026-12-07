//! Windows inside a session: a command per window, running or finished.
//!
//! This is how an owner (the orchestrator) runs a phase's command in a
//! session's worktree and later reads whether it still runs or how it ended.

use crate::client::Context;
use crate::prelude::*;
use komrade_pty::{Pty, PtyBackend, PtyWindow, SpawnOpts};

#[derive(thiserror::Error, Debug)]
pub enum SessionWindowError {
    #[error("No PTY backend available")]
    PtyUnavailable,
    #[error("Failed to restart the session")]
    RestartFailed,
    #[error("Window operation failed")]
    Failed,
}

/// The session's windows; empty if its tmux session is gone.
pub(in crate::client) fn windows<C: Context>(
    ctx: &C,
    session: &Session,
) -> Result<Vec<PtyWindow>, SessionWindowError> {
    let backend = ctx
        .pty()
        .ok_or_raise(|| SessionWindowError::PtyUnavailable)?;
    match backend.connect(&session.pty_name()) {
        Ok(pty) => pty.windows().or_raise(|| SessionWindowError::Failed),
        Err(_) => Ok(Vec::new()),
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
    let backend = ctx
        .pty()
        .ok_or_raise(|| SessionWindowError::PtyUnavailable)?;
    let pty = match backend.connect(&session.pty_name()) {
        Ok(pty) => pty,
        Err(_) => backend
            .spawn_shell(
                &session.pty_name(),
                &session.path,
                SpawnOpts::default().color(ctx.config().projects.color_of(&session.path)),
            )
            .or_raise(|| SessionWindowError::RestartFailed)?,
    };
    pty.run_window(window, cmd, &session.path)
        .or_raise(|| SessionWindowError::Failed)
}

/// Kill the window called `window`, ending its command.
pub(in crate::client) fn kill<C: Context>(
    ctx: &C,
    session: &Session,
    window: &str,
) -> Result<(), SessionWindowError> {
    let pty = connect(ctx, session)?;
    pty.kill_window(window)
        .or_raise(|| SessionWindowError::Failed)
}

/// Rename the window called `window` to `to`.
pub(in crate::client) fn rename<C: Context>(
    ctx: &C,
    session: &Session,
    window: &str,
    to: &str,
) -> Result<(), SessionWindowError> {
    let pty = connect(ctx, session)?;
    pty.rename_window(window, to)
        .or_raise(|| SessionWindowError::Failed)
}

fn connect<C: Context>(
    ctx: &C,
    session: &Session,
) -> Result<<C::Pty as PtyBackend>::Pty, SessionWindowError> {
    let backend = ctx
        .pty()
        .ok_or_raise(|| SessionWindowError::PtyUnavailable)?;
    backend
        .connect(&session.pty_name())
        .or_raise(|| SessionWindowError::Failed)
}
