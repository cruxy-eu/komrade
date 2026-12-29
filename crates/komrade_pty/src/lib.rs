//! A terminal runtime as a contract: [`PtyBackend`] starts sessions and finds them by name, [`Pty`] is the handle of
//! one, and [`PtyStream`] is one that is attached to as bytes. `komrade_tmux` fills it, and `MockPtyBackend` in tests.
//!
//! Every call blocks until the runtime answered. The async `Client` of `komrade_machine` calls it directly, so whoever
//! awaits that does it on a thread that may block, as the daemon does.

mod name;
mod stream;

#[cfg(any(test, feature = "test-support"))]
mod mock;
#[cfg(any(test, feature = "test-support"))]
pub use mock::{MockPty, MockPtyBackend, MockPtyCall, MockPtyStream};

pub use name::PtyName;
pub use stream::{
    PtySize, PtyStream, ResizeStreamError, SetSizingError, Sizing, StreamEnd, StreamError,
    Streamed, WriteStreamError,
};

use exn::Result;
use std::fmt::Debug;
use std::path::{Path, PathBuf};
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
    #[error("the PTY sessions could not be listed: {reason}")]
    NotListed { reason: String },
}

#[derive(Error, Debug)]
pub enum AttachError {
    #[error("session not found")]
    NotFound,

    #[error("failed to attach")]
    Failed,
    #[error("no terminal client is there to show it in")]
    NoClient,
    #[error("the backend cannot switch clients")]
    Unsupported,
}

#[derive(Error, Debug)]
pub enum ScreenError {
    #[error("the screen could not be read: {reason}")]
    NotRead { reason: String },
}

#[derive(Error, Debug)]
pub enum TypeError {
    #[error("the shell in it does not read what is typed yet")]
    NotReady,
    #[error("nothing could be typed in it: {reason}")]
    NotTyped { reason: String },
}

#[derive(Error, Debug)]
pub enum RenameError {
    #[error("failed to rename the session to '{0}'")]
    Failed(PtyName),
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

#[derive(Error, Debug)]
pub enum AnnounceError {
    #[error("the backend has no status line")]
    Unsupported,
    #[error("failed to announce")]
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

/// A PTY session that is alive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlivePty {
    pub name: PtyName,
    /// The directory it belongs to: the one it was started for, or else the one it was started in.
    pub directory: PathBuf,
    /// Whether it says itself that it belongs to that directory, as one does that komrade started.
    pub is_marked: bool,
    pub started_by: StartedBy,
    /// Whether a terminal client shows it, a [`PtyStream`] among them.
    pub attached: bool,
    /// When something last happened in it, in seconds.
    pub last_active: u64,
    /// Its windows, in order.
    pub windows: Vec<AliveWindow>,
}

/// Who started a PTY session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StartedBy {
    Komrade,
    /// Nothing says that komrade did: I started it by hand, or a komrade did that did not say so yet.
    #[default]
    NotKnown,
}

/// A window of a PTY session that is alive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliveWindow {
    pub index: u32,
    pub name: String,
    /// Whether it is the session's current window.
    pub active: bool,
}

/// Factory for creating and reconnecting to PTY sessions.
pub trait PtyBackend: Debug + Send + Sync {
    type Pty: Pty + Send + 'static;

    /// Spawn a command in a detached PTY session called `name`, returning a handle.
    fn spawn(&self, cmd: &str, name: &PtyName, cwd: &Path) -> Result<Self::Pty, SpawnError>;

    /// Spawn the user's shell in a detached PTY session called `name`,
    /// returning a handle. The backend decides which shell that is.
    fn spawn_shell(&self, name: &PtyName, cwd: &Path) -> Result<Self::Pty, SpawnError>;

    /// Reconnect to an existing PTY session by name.
    fn connect(&self, name: &PtyName) -> Result<Self::Pty, ConnectError>;

    /// The PTY sessions that are alive, whoever started them.
    fn alive(&self) -> Result<Vec<AlivePty>, ConnectError>;
}

/// Handle to a running PTY session.
pub trait Pty: Debug {
    type Stream: PtyStream + 'static;

    /// Attach the current terminal to this session (blocks).
    fn attach(&self) -> Result<(), AttachError>;

    /// Attach to this session as a stream, which is a client of `size`. It is no client of the user's:
    /// [`switch_to`](Self::switch_to) never picks it, and [`send_clients_to`](Self::send_clients_to) leaves it, so it
    /// ends with this session.
    fn stream(&self, size: PtySize, sizing: Sizing) -> Result<Self::Stream, StreamError>;

    /// Show this session in the user's active terminal client without blocking
    /// (for tmux: `switch-client`). Backends without clients return
    /// [`AttachError::Unsupported`], and [`AttachError::NoClient`] says that the user has none open.
    fn switch_to(&self) -> Result<(), AttachError>;

    /// Show this session in the terminal client called `client` without blocking (for tmux: `switch-client -c`).
    /// Backends without clients return [`AttachError::Unsupported`].
    fn switch_client(&self, client: &str) -> Result<(), AttachError>;

    /// What is on the screen of its current window now, as text.
    fn screen(&self) -> Result<String, ScreenError>;

    /// Type `line` as it is, and press Enter, in the pane that was its active one when this was first asked of the
    /// handle. Nothing is typed while no shell reads there, which is [`TypeError::NotReady`]: the shell would show the
    /// line twice or lose it, or something else would take it.
    /// The keys that were [kept out](Self::keep_keys_out) come in again with the line, and not before it.
    fn type_line(&self, line: &str) -> Result<(), TypeError>;

    /// Let no key into the pane that [`type_line`](Self::type_line) types in, so that nothing I type meanwhile is in
    /// front of the line. They are lost, and the status line says `why`, unless the session has one of its own. They come
    /// in again after some seconds, also when this program ends, and the status line is as it was.
    fn keep_keys_out(&self, why: &str) -> Result<(), TypeError>;

    /// Let the keys in again that were kept out.
    fn let_keys_in(&self) -> Result<(), TypeError>;

    /// Show the session called `to` in every terminal client of the user that shows
    /// this session (for tmux: `switch-client -c` for each of its clients).
    /// Backends without clients return [`AttachError::Unsupported`].
    fn send_clients_to(&self, to: &PtyName) -> Result<(), AttachError>;

    /// Show `lines` on this session's status line, the first one stressed,
    /// in place of what it showed. Backends without a status line return
    /// [`AnnounceError::Unsupported`].
    fn announce(&self, lines: &[String]) -> Result<(), AnnounceError>;

    /// Call this session `to`. What runs in it and the clients that show it stay. This handle has the old name.
    fn rename(&self, to: &PtyName) -> Result<(), RenameError>;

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
