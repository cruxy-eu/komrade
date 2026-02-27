mod dtach;

#[cfg(any(test, feature = "test-support"))]
mod mock;
#[cfg(any(test, feature = "test-support"))]
pub use mock::{MockPty, MockPtyBackend, MockPtyCall};

pub use dtach::{DtachBackend, DtachPty};

use std::fmt::Debug;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum PtyError {
    #[error("dtach not found — install via `brew install dtach` or `apt install dtach`")]
    DtachNotFound,
    #[error("Failed to spawn process '{cmd}': {source}")]
    SpawnFailed {
        cmd: String,
        #[source]
        source: std::io::Error,
    },
    #[error("Failed to attach to socket {}: {source}", socket.display())]
    AttachFailed {
        socket: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Socket not found: {}", socket.display())]
    SocketNotFound { socket: PathBuf },
    #[error("Process is dead: {}", socket.display())]
    ProcessDead { socket: PathBuf },
    #[error("Failed to kill process: {source}")]
    KillFailed {
        #[source]
        source: std::io::Error,
    },
}

/// Factory for creating and reconnecting to PTY sessions.
pub trait PtyBackend: Debug + Send + Sync {
    type Pty: Pty;

    /// Spawn a command in a detached PTY, returning a handle.
    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<Self::Pty, PtyError>;

    /// Reconnect to an existing PTY session by socket path.
    fn connect(&self, socket: &Path) -> Result<Self::Pty, PtyError>;
}

/// Handle to a running PTY session.
pub trait Pty: Debug {
    /// Attach the current terminal to this session (blocks).
    fn attach(&self) -> Result<(), PtyError>;

    /// Return the shell command that attaches to this session.
    fn attach_cmd(&self) -> String;

    /// Check if the process is still alive.
    fn is_alive(&self) -> Result<bool, PtyError>;

    /// Kill the process and clean up the socket.
    fn kill(&self) -> Result<(), PtyError>;

    /// The socket path for this session.
    fn socket(&self) -> &Path;
}
