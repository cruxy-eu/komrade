//! tmux behind the contract of `komrade_pty`: with [`TmuxPtyBackend`] each session is one on my default tmux server.
//! With [`TmuxSeat`] it is also where I sit, behind the contract `Seat` of `komrade_session`: a client of that server.
//!
//! - Every command is made by a [`client::Backend`], which drops the variables that make a command one of an agent. The
//!   first command starts the server, which hands its environment to every shell from then on.
//! - A session that is listed is named by the ID that tmux gives it, `$3:`. In a name, tmux reads a `.`, a `:` or a `$`
//!   as something else.
//! - What draws a [`TmuxStream`] is a client of tmux too, and no window of mine: `pty::clients` tells them apart.
//! - No test talks to my server: it has a mock, or a server of its own, [`client::RawBackend::on_socket`].

pub mod pty;
pub use pty::{TmuxEnvironment, TmuxPty, TmuxPtyBackend, TmuxSeat, TmuxStream};
pub mod window;
pub use window::{
    Context, MockCall, MockContext, MockWindow, MockWindows, TmuxContext, TmuxWindow, TmuxWindows,
    Window, WindowId, Windows,
};
pub mod client;
pub mod prelude;
pub use client::Client;

#[derive(thiserror::Error, Debug)]
pub enum TmuxError {
    #[error("Failed to execute tmux command: {0}")]
    CommandError(String),
    #[error("tmux is not available")]
    NotAvailable,
    #[error("Invalid window ID: {0}")]
    InvalidWindowId(String),
    #[error("{0}")]
    IoError(#[from] std::io::Error),
    #[error("Command failed")]
    CommandFailed,
    /// It was given up, and may have been carried out all the same.
    #[error("tmux did not answer within {} seconds", within.as_secs_f32())]
    NoAnswer { within: std::time::Duration },
    /// It ran, and may have been carried out.
    #[error("the answer of tmux could not be read: {reason}")]
    NotRead { reason: String },
    /// Nothing came of it: another command waits for the answer already.
    #[error("tmux does not answer")]
    NotAsked,
}

/// Whether tmux did what a command that failed asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CarriedOut {
    No,
    /// It may have.
    NotKnown,
}

impl TmuxError {
    pub(crate) fn carried_out(&self) -> CarriedOut {
        match self {
            Self::NoAnswer { .. } | Self::NotRead { .. } => CarriedOut::NotKnown,
            // tmux was never started: what goes wrong later is a `NotRead`.
            Self::IoError(_) | Self::NotAvailable | Self::NotAsked | Self::InvalidWindowId(_) => {
                CarriedOut::No
            }
            // tmux said that it did not. Of several commands, those after the one that failed were not begun.
            Self::CommandError(_) | Self::CommandFailed => CarriedOut::No,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_that_did_not_say_what_it_did_may_have_been_carried_out() {
        let reason = "the pipe broke".to_owned();
        let within = std::time::Duration::from_secs(1);

        for error in [
            TmuxError::NotRead { reason },
            TmuxError::NoAnswer { within },
        ] {
            assert_eq!(error.carried_out(), CarriedOut::NotKnown, "{error}");
        }
    }

    #[test]
    fn a_command_that_tmux_refused_or_that_never_reached_it_was_not_carried_out() {
        for error in [
            TmuxError::IoError(std::io::ErrorKind::NotFound.into()),
            TmuxError::NotAsked,
            TmuxError::CommandError("can't find pane: %3".to_owned()),
        ] {
            assert_eq!(error.carried_out(), CarriedOut::No, "{error}");
        }
    }
}
