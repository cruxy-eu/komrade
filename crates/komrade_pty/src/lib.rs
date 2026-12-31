//! A terminal runtime as a contract: [`PtyBackend`] starts sessions and finds them by name, [`Pty`] is the handle of
//! one, and [`PtyStream`] is one that is attached to as bytes. `komrade_tmux` fills it, and `MockPtyBackend` in tests.
//!
//! [`said_by`] is for whoever runs a command that is not to be waited for without end, as `tmux`, and [`listed_by`] for
//! one that lists something, as `ps`.
//!
//! Every call blocks until the runtime answered. The async `Client` of `komrade_machine` calls it directly, so whoever
//! awaits that does it on a thread that may block, as the daemon does.

mod name;
mod said;
mod stream;

#[cfg(any(test, feature = "test-support"))]
mod mock;
#[cfg(any(test, feature = "test-support"))]
pub use mock::{MockPty, MockPtyBackend, MockPtyCall, MockPtyStream};

pub use name::PtyName;
pub use said::{ListedError, SaidError, listed_by, said_by};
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
    #[error("failed to spawn process '{command}': {reason}")]
    Failed { command: String, reason: String },
    #[error("failed to spawn a shell in session '{name}': {reason}")]
    ShellFailed { name: PtyName, reason: String },
    #[error("whether the session '{name}' started is not known: {reason}")]
    NotKnown { name: PtyName, reason: String },
}

#[derive(Error, Debug)]
pub enum ConnectError {
    #[error("session not found")]
    NotFound,
    #[error("the PTY sessions could not be listed: {reason}")]
    NotListed { reason: String },
    /// The program that has the sessions is not on this machine.
    #[error("the PTY sessions could not be listed: {reason}")]
    NotInstalled { reason: String },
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
    #[error("whether it was typed is not known: {reason}")]
    NotKnown { reason: String },
}

#[derive(Error, Debug)]
pub enum RenameError {
    #[error("failed to rename the session to '{0}'")]
    Failed(PtyName),
    /// It went since it was found, or has another name.
    #[error("the session is not there any more")]
    NotThere,
    /// It may have the new name.
    #[error("whether the session was renamed to '{to}' is not known: {reason}")]
    NotKnown { to: PtyName, reason: String },
}

#[derive(Error, Debug)]
pub enum KillError {
    #[error("failed to kill process")]
    Failed,
    #[error("whether it ended is not known: {reason}")]
    NotKnown { reason: String },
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
    /// A window that was asked for may be open and run its command, and one that was to go or to be renamed may have been.
    #[error("whether the window operation was done is not known: {reason}")]
    NotKnown { reason: String },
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
    /// What it was [renamed for](Pty::rename), as it says itself.
    pub renamed_for: Option<String>,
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

    /// Attach to this session as a stream, which is a client of `size`. It is no client of the user's, and shows no
    /// other session than this one, so it ends with it.
    fn stream(&self, size: PtySize, sizing: Sizing) -> Result<Self::Stream, StreamError>;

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

    /// Call this session `to`, and have it say that this was for `whom`. It never has the new name without saying so.
    /// What runs in it and the clients that show it stay. This handle has the old name.
    fn rename(&self, to: &PtyName, whom: &str) -> Result<(), RenameError>;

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
