//! What the sessions need from outside: a store for their records, and the terminals of the machine.
//!
//! The core calls neither: it says what to ask in its outputs, and the edge asks.
//! The traits are there so that the edge and every implementation agree on the words.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use komrade_kernel::{SessionId, SessionName};

use crate::place::Place;
use crate::session::Session;
use crate::terminal::TerminalName;
use crate::token::TokenKey;

/// Where the records of the sessions of this machine are kept, one for each session.
pub trait SessionStore: Send + Sync {
    /// Every record that is kept, the newest first. A record that cannot be read is left out.
    fn load(&self) -> impl Future<Output = Result<Vec<Session>, SessionStoreError>> + Send;

    /// The ID of every record that is kept, also of one that [`load`](Self::load) leaves out because it cannot be read.
    fn ids(&self) -> impl Future<Output = Result<BTreeSet<SessionId>, SessionStoreError>> + Send;

    /// Keeps `session`, in place of the record of the same ID.
    fn save(&self, session: &Session)
    -> impl Future<Output = Result<(), SessionStoreError>> + Send;

    /// Keeps `place` in the record of `id` as that is now, and the name it is `renamed` to when it is, and nothing else
    /// of it. When it is not kept any more, it stays gone.
    fn save_place(
        &self,
        id: &SessionId,
        place: &Place,
        renamed: Option<&SessionName>,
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

/// Every store of the sessions, as one trait: what the feature keeps in a daemon's archive.
pub trait SessionStores: Send + Sync {
    type SessionStore: SessionStore;
    type TokenKeyStore: TokenKeyStore;

    fn sessions(&self) -> &Self::SessionStore;
    fn token_key(&self) -> &Self::TokenKeyStore;
}

/// Where the key is kept that signs the tokens of the sessions, so that a token outlives the daemon that made it.
pub trait TokenKeyStore: Send + Sync {
    /// The key, or `None` when none was kept yet. One that cannot be read is an error, and never none.
    fn load(&self) -> impl Future<Output = Result<Option<TokenKey>, TokenKeyStoreError>> + Send;

    /// Keeps the first key. It fails when one is kept already: every token that is out would stop to hold.
    fn save(&self, key: &TokenKey) -> impl Future<Output = Result<(), TokenKeyStoreError>> + Send;
}

/// Why the key of the tokens was not read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the key of the sessions' tokens could not be read or written where it is kept: {reason}")]
pub struct TokenKeyStoreError {
    pub reason: String,
}

/// The terminals of this machine, which run whether I look at them or not. Where I look at one is a
/// [`Seat`](crate::Seat).
pub trait Terminals: Send + Sync {
    type Attached: AttachedTerminal;

    /// The terminals that are alive, whoever started them.
    fn live(
        &self,
    ) -> impl Future<Output = Result<BTreeMap<TerminalName, LiveTerminal>, ListTerminalsError>> + Send;

    /// What is on the screen of a terminal now, as text: that of its active window.
    fn read(
        &self,
        name: &TerminalName,
    ) -> impl Future<Output = Result<String, ReadTerminalError>> + Send;

    /// What runs in a terminal now, in all of its windows.
    fn running(
        &self,
        name: &TerminalName,
    ) -> impl Future<Output = Result<Running, RunningError>> + Send;

    /// Starts a terminal, detached.
    fn start(
        &self,
        start: &StartTerminal,
    ) -> impl Future<Output = Result<(), StartTerminalError>> + Send;

    /// Attaches to a terminal as a stream of bytes, for whoever draws it themselves.
    ///
    /// Nobody sits there: a [`Seat`](crate::Seat) never shows another terminal in its place, so it ends with its own.
    fn attach(
        &self,
        name: &TerminalName,
        size: TerminalSize,
        sizing: Sizing,
    ) -> impl Future<Output = Result<Self::Attached, AttachTerminalError>> + Send;

    /// Gives the terminal of the session `of` another name. What runs in it and the clients that show it stay. From then
    /// on it says [whose it is](LiveTerminal::renamed_for), and it never has the new name without saying so.
    fn rename(
        &self,
        of: &SessionId,
        from: &TerminalName,
        to: &TerminalName,
    ) -> impl Future<Output = Result<(), RenameTerminalError>> + Send;

    /// Ends a terminal, and what runs in it. One that is not alive has ended.
    fn end(&self, name: &TerminalName)
    -> impl Future<Output = Result<(), EndTerminalError>> + Send;
}

/// A terminal that is attached to as a stream.
///
/// Every method takes `&self`, so that whoever waits for what comes next can type meanwhile. Dropping it detaches, and
/// never ends the terminal.
pub trait AttachedTerminal: Send + Sync {
    /// What comes next. It can be given up while it waits, and nothing is lost. One waits for it at a time.
    ///
    /// Little is read ahead: while nobody asks, the terminal is held back, and its runtime goes on from what the screen
    /// shows by then. Once it ended, it says so again each time.
    fn next(&self) -> impl Future<Output = FromTerminal> + Send;

    /// Types `bytes`, as a terminal sends the keys that I press. Waits while what was typed before is not taken yet.
    /// What is typed while the terminal ends may be lost without an error.
    fn type_bytes(&self, bytes: Vec<u8>)
    -> impl Future<Output = Result<(), TypeBytesError>> + Send;

    /// Draws at another size from now on. Does nothing once it ended.
    fn resize(
        &self,
        size: TerminalSize,
    ) -> impl Future<Output = Result<(), ResizeTerminalError>> + Send;

    /// Changes whether its size counts, from now on. [`Sizing::Fits`] takes effect also when another client was used
    /// since, and saying it again takes the size back from one. Does nothing once it ended.
    /// It takes its turn after what was typed before.
    fn set_sizing(&self, sizing: Sizing)
    -> impl Future<Output = Result<(), SetSizingError>> + Send;
}

/// What an attached terminal hands out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FromTerminal {
    /// What to draw, in the escape sequences of an xterm. A chunk ends anywhere, also within a character.
    Bytes(Vec<u8>),
    Ended(AttachEnd),
}

/// Why nothing comes from an attached terminal any more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachEnd {
    /// The terminal ended.
    TerminalEnded,
    /// The terminal goes on without it: it was detached, or it was sent to another terminal, from inside this one or by
    /// a script. It shows the one that it was opened for, and no other.
    Detached,
    /// It failed, and the terminal goes on.
    Failed { reason: String },
}

/// How big a terminal is drawn, in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    pub columns: u16,
    pub rows: u16,
}

/// Whose size a terminal takes, of those it is shown in: it looks the same in all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sizing {
    /// The terminal fits here, until I use another client that shows it. For the window that I am in.
    Fits,
    /// The size here gives way to that of my other terminal windows. The terminal is then drawn cut off, or with room to
    /// spare. One window that is open anywhere is enough, also when it shows another terminal: this one then keeps the
    /// size that it has. While none is open, the terminal fits here after all.
    GivesWay,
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
    /// The session that it was renamed for, as it says itself. One that never was says nothing.
    pub renamed_for: Option<SessionId>,
    /// Whether a terminal client shows it. One that is [attached](Terminals::attach) as a stream counts.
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
            renamed_for: None,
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
    /// The same, once it ran `line` as the first thing. It stays when that ends.
    ShellAfter { line: String },
    /// A command, and the terminal ends when it does.
    Command { command: String },
}

impl Runs {
    /// My shell, which runs `first` first when there is such a line.
    pub fn shell(first: Option<String>) -> Self {
        match first {
            Some(line) => Self::ShellAfter { line },
            None => Self::Shell,
        }
    }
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

/// Whether anything would be lost if a terminal ended now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Running {
    /// No more than shells that wait for a line.
    Nothing,
    /// A program, also one in the background.
    AProgram,
}

/// Why it is not known what runs in a terminal.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunningError {
    #[error("no terminal is called `{name}`")]
    NotThere { name: TerminalName },
    #[error("what runs in the terminal `{name}` is not known: {reason}")]
    NotKnown { name: TerminalName, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartTerminalError {
    #[error("the terminal `{name}` could not be started: {reason}")]
    NotStarted { name: TerminalName, reason: String },
    /// Nobody said in time how it went, so it may run.
    #[error("whether the terminal `{name}` started is not known: {reason}")]
    Unclear { name: TerminalName, reason: String },
}

/// Why a terminal was not attached to.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AttachTerminalError {
    #[error("no terminal is called `{name}`")]
    NotThere { name: TerminalName },
    /// It may pass by itself, as when what runs the terminals does not answer in time.
    #[error("the terminal `{name}` could not be attached to: {reason}")]
    NotAttached { name: TerminalName, reason: String },
    /// Nothing on this machine runs terminals, so there is no use in another try.
    #[error("the terminal `{name}` could not be attached to: {reason}")]
    NoRuntime { name: TerminalName, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("whether the size of an attached terminal counts could not be changed: {reason}")]
pub struct SetSizingError {
    pub reason: String,
}

/// Why something was not typed: the attached terminal ended, and [`AttachedTerminal::next`] says why.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("nothing is typed in a terminal that is not attached any more")]
pub struct TypeBytesError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the terminal could not be drawn at another size: {reason}")]
pub struct ResizeTerminalError {
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenameTerminalError {
    #[error("the terminal `{from}` could not be renamed to `{to}`: {reason}")]
    NotRenamed {
        from: TerminalName,
        to: TerminalName,
        reason: String,
    },
    /// Nobody said how it went, so it may have the new name.
    #[error("whether the terminal `{from}` was renamed to `{to}` is not known: {reason}")]
    Unclear {
        from: TerminalName,
        to: TerminalName,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the terminal `{name}` could not be ended: {reason}")]
pub struct EndTerminalError {
    pub name: TerminalName,
    pub reason: String,
}
