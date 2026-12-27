//! What the sessions need from outside: a store for their records, and the terminals of the machine.
//!
//! The core calls neither: it says what to ask in its outputs, and the edge asks.
//! The traits are there so that the edge and every implementation agree on the words.

use std::collections::BTreeMap;
use std::path::PathBuf;

use komrade_kernel::SessionId;

use crate::place::Place;
use crate::session::Session;
use crate::terminal::{ClientName, TerminalName};

/// Where the records of the sessions of this machine are kept, one for each session.
pub trait SessionStore: Send + Sync {
    /// Every record that is kept, the newest first. A record that cannot be read is left out.
    fn load(&self) -> impl Future<Output = Result<Vec<Session>, SessionStoreError>> + Send;

    /// Keeps `session`, in place of the record of the same ID.
    fn save(&self, session: &Session)
    -> impl Future<Output = Result<(), SessionStoreError>> + Send;

    /// Keeps `place` in the record of `id` as that is now, and nothing else of it. When it is not kept any more, it
    /// stays gone.
    fn save_place(
        &self,
        id: &SessionId,
        place: &Place,
    ) -> impl Future<Output = Result<(), SessionStoreError>> + Send;

    /// Removes the record of `id`. Removing one that is not kept changes nothing.
    fn remove(&self, id: &SessionId) -> impl Future<Output = Result<(), SessionStoreError>> + Send;
}

/// Why the records of the sessions were not read or written.
///
/// All three fail in one way for the sessions, which then answer that what was asked did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the sessions could not be read or written where they are kept: {reason}")]
pub struct SessionStoreError {
    pub reason: String,
}

/// The terminals of this machine: tmux sessions on its default server.
pub trait Terminals: Send + Sync {
    /// The terminals that are alive, whoever started them.
    fn live(
        &self,
    ) -> impl Future<Output = Result<BTreeMap<TerminalName, LiveTerminal>, ListTerminalsError>> + Send;

    /// What is on the screen of a terminal now, as text: that of its active window.
    fn read(
        &self,
        name: &TerminalName,
    ) -> impl Future<Output = Result<String, ReadTerminalError>> + Send;

    /// Starts a terminal, detached.
    fn start(
        &self,
        start: &StartTerminal,
    ) -> impl Future<Output = Result<(), StartTerminalError>> + Send;

    /// Shows a terminal in a terminal client: switches a client to it, or attaches this terminal to it.
    /// Attaching returns when I detach.
    fn show(
        &self,
        name: &TerminalName,
        how: Show,
    ) -> impl Future<Output = Result<(), ShowTerminalError>> + Send;

    /// Gives a terminal another name. What runs in it and the clients that show it stay.
    fn rename(
        &self,
        from: &TerminalName,
        to: &TerminalName,
    ) -> impl Future<Output = Result<(), RenameTerminalError>> + Send;

    /// Shows `to` in every client that shows `from`, so that ending `from` closes no terminal window.
    fn send_clients(
        &self,
        from: &TerminalName,
        to: &TerminalName,
    ) -> impl Future<Output = Result<(), SendClientsError>> + Send;

    /// Shows `lines` on the status line of a terminal, the first one stressed.
    fn announce(
        &self,
        name: &TerminalName,
        lines: &[String],
    ) -> impl Future<Output = Result<(), AnnounceError>> + Send;

    /// Ends a terminal, and what runs in it. One that is not alive has ended.
    fn end(&self, name: &TerminalName)
    -> impl Future<Output = Result<(), EndTerminalError>> + Send;
}

/// A terminal that is alive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveTerminal {
    /// The directory it was started for.
    pub directory: PathBuf,
    /// Whether it says itself that it is that directory's, as one does that komrade started. One that I started there
    /// by hand says nothing.
    pub is_marked: bool,
    pub started_by: StartedBy,
    /// Whether a terminal client shows it.
    pub attached: bool,
    /// When something last happened in it, in seconds: of two, the greater one is later.
    pub last_active: u64,
    /// Its windows, in order. Empty when nobody looked since it was started here.
    pub windows: Vec<TerminalWindow>,
}

impl LiveTerminal {
    /// A terminal that was just started for `directory`, of which nothing else was seen.
    pub fn started_in(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
            is_marked: true,
            started_by: StartedBy::Komrade,
            attached: false,
            last_active: 0,
            windows: Vec::new(),
        }
    }
}

/// Who started a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartedBy {
    Komrade,
    /// Nothing says that komrade did, so it counts as mine.
    NotKnown,
}

/// A window of a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalWindow {
    pub index: u32,
    pub name: String,
    /// Whether it is the one that the terminal shows.
    pub active: bool,
}

/// A terminal to start: my shell in a directory, or a command there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartTerminal {
    pub name: TerminalName,
    pub directory: PathBuf,
    pub runs: Runs,
}

/// What a terminal runs when it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runs {
    /// My shell, as tmux starts it for a session I make by hand.
    Shell,
    /// My shell, with this command typed in it. It stays when the command ends.
    ShellWith { command: String },
    /// A command, and the terminal ends when it does.
    Command { command: String },
}

/// How a terminal is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Show {
    /// My terminal client switches to it, and the call returns at once. From inside tmux, and from the daemon.
    /// Of several clients, the runtime takes the one that I used last.
    Switch,
    /// The terminal client `client` switches to it, and the call returns at once.
    SwitchClient { client: ClientName },
    /// This terminal attaches to it, until I detach. From outside tmux.
    Attach,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the terminals of this machine could not be listed: {reason}")]
pub struct ListTerminalsError {
    pub reason: String,
}

/// Why the screen of a terminal was not read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadTerminalError {
    #[error("no terminal is called `{name}`")]
    NotThere { name: TerminalName },
    #[error("the screen of the terminal `{name}` could not be read: {reason}")]
    NotRead { name: TerminalName, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the terminal `{name}` could not be started: {reason}")]
pub struct StartTerminalError {
    pub name: TerminalName,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the terminal `{name}` could not be shown: {reason}")]
pub struct ShowTerminalError {
    pub name: TerminalName,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the terminal `{from}` could not be renamed to `{to}`: {reason}")]
pub struct RenameTerminalError {
    pub from: TerminalName,
    pub to: TerminalName,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the clients of `{from}` could not be sent to `{to}`: {reason}")]
pub struct SendClientsError {
    pub from: TerminalName,
    pub to: TerminalName,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("nothing could be announced on `{name}`: {reason}")]
pub struct AnnounceError {
    pub name: TerminalName,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the terminal `{name}` could not be ended: {reason}")]
pub struct EndTerminalError {
    pub name: TerminalName,
    pub reason: String,
}
