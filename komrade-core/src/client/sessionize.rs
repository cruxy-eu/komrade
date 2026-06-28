//! Open (or switch to) a tmux session for a session's worktree.
//!
//! Mirrors the tmux-sessionizer workflow: create-or-switch a tmux session named
//! after the worktree directory, rooted at the worktree path. The pure tmux
//! commands live in `komrade-tmux`; this use case is the workflow over them.

use crate::client::Context;
use crate::prelude::*;
use komrade_tmux::client::{Client as TmuxClient, Execute, Operations};
use std::path::Path;

#[derive(thiserror::Error, Debug)]
pub enum SessionizeError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Failed to open tmux session")]
    TmuxFailed,
}

pub(in crate::client) fn sessionize<C: Context>(
    ctx: &C,
    query: &str,
) -> Result<Session, SessionizeError> {
    let session = ctx
        .sessions()
        .find_one(query)
        .or_raise(|| SessionizeError::NotFound(query.to_string()))?;

    open_or_switch(&tmux_session_name(&session), &session.path)
        .or_raise(|| SessionizeError::TmuxFailed)?;

    ctx.config().terminal.bring_to_front();

    Ok(session)
}

/// tmux session name from the worktree directory.
///
/// `.` and `:` are special in tmux targets, so they are replaced (matching the
/// tmux-sessionizer's `tr . _`).
fn tmux_session_name(session: &Session) -> String {
    session
        .dir_name()
        .unwrap_or("komrade")
        .replace(['.', ':'], "_")
}

/// Create the session detached if it doesn't exist, then switch the client to it.
fn open_or_switch(name: &str, cwd: &Path) -> std::result::Result<(), komrade_tmux::TmuxError> {
    let tmux = TmuxClient::raw();
    if !tmux.has_session(name).execute()? {
        tmux.new_session()
            .detached()
            .session_name(name)
            .start_directory(&cwd.to_string_lossy())
            .execute()?;
    }
    tmux.switch_client(name).execute()
}
