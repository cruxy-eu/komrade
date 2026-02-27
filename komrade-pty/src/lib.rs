mod dtach;
mod socket;

#[cfg(any(test, feature = "test-support"))]
mod mock;
#[cfg(any(test, feature = "test-support"))]
pub use mock::{MockPty, MockPtyBackend, MockPtyCall};

pub use dtach::{DtachBackend, DtachNotFound, DtachPty};
pub use socket::Socket;

use exn::Result;
use std::fmt::Debug;
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum SpawnError {
    #[error("failed to spawn process '{0}'")]
    Failed(String),
}

#[derive(Error, Debug)]
pub enum ConnectError {
    #[error("session not found")]
    NotFound,

    #[error("session unavailable")]
    Unavailable,
}

#[derive(Error, Debug)]
pub enum AttachError {
    #[error("session not found")]
    NotFound,

    #[error("failed to attach")]
    Failed,
}

#[derive(Error, Debug)]
pub enum KillError {
    #[error("failed to kill process")]
    Failed,
}

#[derive(Error, Debug)]
pub enum AliveError {
    #[error("failed to check process status")]
    Failed,
}

/// Factory for creating and reconnecting to PTY sessions.
pub trait PtyBackend: Debug + Send + Sync {
    type Pty: Pty;

    /// Spawn a command in a detached PTY, returning a handle.
    fn spawn(&self, cmd: &str, socket: &Socket, cwd: &Path) -> Result<Self::Pty, SpawnError>;

    /// Reconnect to an existing PTY session by socket path.
    fn connect(&self, socket: &Socket) -> Result<Self::Pty, ConnectError>;
}

/// Handle to a running PTY session.
pub trait Pty: Debug {
    /// Attach the current terminal to this session (blocks).
    fn attach(&self) -> Result<(), AttachError>;

    /// Return the shell command that attaches to this session.
    fn attach_cmd(&self) -> String;

    /// Check if the process is still alive.
    fn is_alive(&self) -> Result<bool, AliveError>;

    /// Kill the process and clean up the socket.
    fn kill(&self) -> Result<(), KillError>;

    /// The socket path for this session.
    fn socket(&self) -> &Socket;
}
