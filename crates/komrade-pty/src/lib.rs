mod color;
mod name;

#[cfg(any(test, feature = "test-support"))]
mod mock;
#[cfg(any(test, feature = "test-support"))]
pub use mock::{MockPty, MockPtyBackend, MockPtyCall};

pub use color::{PtyColor, PtyColorError};
pub use name::PtyName;

use exn::Result;
use std::fmt::Debug;
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum SpawnError {
    #[error("failed to spawn process '{0}'")]
    Failed(String),
    #[error("failed to spawn a shell in session '{0}'")]
    ShellFailed(PtyName),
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

/// Error from a window operation.
#[derive(Error, Debug)]
pub enum WindowError {
    #[error("the backend has no windows")]
    Unsupported,
    #[error("no window named '{0}'")]
    NotFound(String),
    #[error("window operation failed")]
    Failed,
}

/// A window inside a PTY session: one command, running or finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtyWindow {
    pub name: String,
    pub state: WindowState,
}

/// Whether a window's command still runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowState {
    Running,
    /// The command ended with this exit status; the window keeps its output.
    Exited(i32),
}

/// How a PTY session is started, beyond its command, name and directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpawnOpts {
    /// The colour the session says it is shown in. None by default.
    pub color: Option<PtyColor>,
}

impl SpawnOpts {
    pub fn color(mut self, color: impl Into<Option<PtyColor>>) -> Self {
        self.color = color.into();
        self
    }
}

/// Factory for creating and reconnecting to PTY sessions.
pub trait PtyBackend: Debug + Send + Sync {
    type Pty: Pty;

    /// Spawn a command in a detached PTY session called `name`, returning a
    /// handle.
    fn spawn(
        &self,
        cmd: &str,
        name: &PtyName,
        cwd: &Path,
        opts: SpawnOpts,
    ) -> Result<Self::Pty, SpawnError>;

    /// Spawn the user's shell in a detached PTY session called `name`,
    /// returning a handle. The backend decides which shell that is.
    fn spawn_shell(
        &self,
        name: &PtyName,
        cwd: &Path,
        opts: SpawnOpts,
    ) -> Result<Self::Pty, SpawnError>;

    /// Reconnect to an existing PTY session by name.
    fn connect(&self, name: &PtyName) -> Result<Self::Pty, ConnectError>;

    /// Reconnect to the PTY session that belongs to the directory `dir`,
    /// whatever it is called: the one started for it, or else one that was
    /// started in it. A name says nothing about that: two directories may
    /// be called the same.
    fn connect_at(&self, dir: &Path) -> Result<Self::Pty, ConnectError>;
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

    /// Run `cmd` in `cwd` in a new window called `window`. The window stays
    /// after the command ends, keeping its output and exit status.
    fn run_window(&self, window: &str, cmd: &str, cwd: &Path) -> Result<(), WindowError>;

    /// The session's windows, in order.
    fn windows(&self) -> Result<Vec<PtyWindow>, WindowError>;

    /// Kill the window called `window`, ending its command.
    fn kill_window(&self, window: &str) -> Result<(), WindowError>;

    /// Rename the window called `window` to `to`.
    fn rename_window(&self, window: &str, to: &str) -> Result<(), WindowError>;
}
