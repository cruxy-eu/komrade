mod name;

#[cfg(any(test, feature = "test-support"))]
mod mock;
#[cfg(any(test, feature = "test-support"))]
pub use mock::{MockPty, MockPtyBackend, MockPtyCall};

pub use name::PtyName;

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
    #[error("the backend cannot switch clients")]
    Unsupported,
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

    /// Spawn a command in a detached PTY session called `name`, returning a handle.
    fn spawn(&self, cmd: &str, name: &PtyName, cwd: &Path) -> Result<Self::Pty, SpawnError>;

    /// Reconnect to an existing PTY session by name.
    fn connect(&self, name: &PtyName) -> Result<Self::Pty, ConnectError>;
}

/// Handle to a running PTY session.
pub trait Pty: Debug {
    /// Attach the current terminal to this session (blocks).
    fn attach(&self) -> Result<(), AttachError>;

    /// Show this session in the user's active terminal client without blocking
    /// (for tmux: `switch-client`). Backends without clients return
    /// [`AttachError::Unsupported`].
    fn switch_to(&self) -> Result<(), AttachError>;

    /// Check if the process is still alive.
    fn is_alive(&self) -> Result<bool, AliveError>;

    /// Kill the process and clean up.
    fn kill(&self) -> Result<(), KillError>;

    /// This session's name.
    fn name(&self) -> &PtyName;
}
