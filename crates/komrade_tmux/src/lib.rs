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
