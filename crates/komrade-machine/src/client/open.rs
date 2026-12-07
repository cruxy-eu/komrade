//! Open an existing session: show its tmux session, restarting it if it is gone.

use crate::client::Context;
use crate::prelude::*;
use komrade_pty::{Pty, PtyBackend, SpawnOpts};

/// How to show the session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OpenMode {
    /// Switch the active tmux client to it, without blocking. Used from inside
    /// tmux and by the daemon.
    #[default]
    Switch,
    /// Attach the current terminal to it (blocks). Used outside tmux.
    Attach,
}

#[derive(Debug, Default)]
pub struct OpenSessionOpts {
    pub mode: OpenMode,
    /// Bring the terminal emulator to the foreground afterwards (see the
    /// `[terminal]` config), e.g. when opening from the console.
    pub focus_terminal: bool,
}

#[derive(thiserror::Error, Debug)]
pub enum OpenSessionError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Multiple sessions match '{0}'")]
    Ambiguous(String, Vec<Session>),
    #[error("Session is stale (worktree no longer exists)")]
    Stale(Session),
    #[error("No PTY backend available")]
    PtyUnavailable,
    #[error("Failed to restart the session")]
    RespawnPtyFailed,
    #[error("Failed to switch to the session")]
    SwitchFailed,
    #[error("Failed to attach to the session")]
    AttachFailed,
}

#[derive(Debug)]
pub struct OpenSessionOutput {
    pub session: Session,
    /// The session's tmux session was gone and has been started again.
    pub restarted: bool,
}

pub(in crate::client) fn open_session<C: Context>(
    ctx: &C,
    query: &str,
    opts: OpenSessionOpts,
) -> Result<OpenSessionOutput, OpenSessionError> {
    let mut session = match ctx.sessions().find_one(query) {
        Ok(s) => s,
        Err(e) => match &*e {
            RegistryError::NotFound(q) => bail!(OpenSessionError::NotFound(q.clone())),
            RegistryError::Ambiguous(q, sessions) => {
                bail!(OpenSessionError::Ambiguous(q.clone(), sessions.clone()))
            }
            _ => bail!(OpenSessionError::NotFound(query.to_string())),
        },
    };

    if session.is_stale() {
        bail!(OpenSessionError::Stale(session));
    }

    let backend = ctx.pty().ok_or_raise(|| OpenSessionError::PtyUnavailable)?;
    let (pty, restarted) = match backend.connect(&session.pty_name()) {
        Ok(pty) => (pty, false),
        Err(_) => (respawn_pty(ctx, backend, &mut session)?, true),
    };

    match opts.mode {
        OpenMode::Switch => pty
            .switch_to()
            .or_raise(|| OpenSessionError::SwitchFailed)?,
        OpenMode::Attach => pty.attach().or_raise(|| OpenSessionError::AttachFailed)?,
    }

    if opts.focus_terminal {
        ctx.config().terminal.bring_to_front();
    }

    Ok(OpenSessionOutput { session, restarted })
}

fn respawn_pty<C: Context>(
    ctx: &C,
    backend: &C::Pty,
    session: &mut Session,
) -> Result<<C::Pty as PtyBackend>::Pty, OpenSessionError> {
    let opts = SpawnOpts::default().color(ctx.config().projects.color_of(&session.path));
    let pty = backend
        .spawn_shell(&session.pty_name(), &session.path, opts)
        .or_raise(|| OpenSessionError::RespawnPtyFailed)?;
    session.pty_name = Some(pty.name().clone());
    ctx.sessions()
        .save(session)
        .or_raise(|| OpenSessionError::RespawnPtyFailed)?;
    Ok(pty)
}
