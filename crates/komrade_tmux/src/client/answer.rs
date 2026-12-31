//! What a tmux command says, within the time that it has for that.

use std::process::Child;
use std::time::Duration;

use komrade_pty::{SaidError, said_by};

use super::CmdProcess;
use crate::TmuxError;

/// Whom a command waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitsFor {
    /// It is given up when tmux does not answer in time.
    Tmux,
    /// So is this one, but the server that it may start reads my configuration first.
    TmuxThatStarts,
    /// I answer when I like.
    Me,
}

/// Reads all that `child` says, and waits for its end. It is ended when that takes longer than `within`.
pub(super) fn answered(child: Child, within: Duration) -> Result<CmdProcess, TmuxError> {
    let (child, [stdout, stderr]) = said_by(child, within).map_err(not_answered)?;
    Ok(CmdProcess {
        stdout: Box::new(std::io::Cursor::new(stdout)),
        stderr: Box::new(std::io::Cursor::new(stderr)),
        child: Some(child),
    })
}

fn not_answered(error: SaidError) -> TmuxError {
    match error {
        SaidError::Late { within } => TmuxError::NoAnswer { within },
        SaidError::NotRead { reason } => TmuxError::IoError(std::io::Error::other(reason)),
    }
}
