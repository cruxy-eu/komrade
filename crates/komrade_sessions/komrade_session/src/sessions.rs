//! The sessions of one machine as a state machine.
//!
//! [`Sessions::handle`] takes what happened and returns what should happen, and does none of it.
//! A request is answered in steps: each step is an output that asks a contract for something,
//! and the edge comes back with how that went, under the ticket of the request.
//! What it holds between two inputs is read through its views, which change nothing.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use komrade_agent_status::{AgentStatusChange, Conversation};
use komrade_kernel::{AskedBy, SessionAddress, SessionId, SessionName, WorkspaceAddress};

use crate::contracts::{
    EndTerminalError, LiveTerminal, RenameTerminalError, Runs, SessionStoreError, StartTerminal,
    StartTerminalError, StartedBy, TerminalWindow,
};
use crate::lobby::{Bulletin, Lobby};
use crate::matcher::SessionMatch;
use crate::owner::Owner;
use crate::place::Place;
use crate::seat::{SeatError, Show};
use crate::session::Session;
use crate::terminal::TerminalName;

/// What the sessions of one machine are called.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionAddresses {
    /// Each session that is kept, with the address that it has now, when it has one.
    pub of: BTreeMap<SessionId, Option<SessionAddress>>,
    /// Those whose record cannot be read, which did not end.
    pub not_read: BTreeSet<SessionId>,
    /// The main session of each workspace that has one.
    pub mains: BTreeMap<WorkspaceAddress, SessionId>,
}

/// The sessions of this machine: their records, and what the machine last said of their terminals.
#[derive(Debug, Default)]
pub struct Sessions {
    /// The newest first.
    records: Vec<Session>,
    /// The terminal that the store has for a session, where [another one](Self::find_renamed) was found for it. Nobody else
    /// gets that name: the session would take what has it for its own once it is loaded again.
    kept_terminals: BTreeMap<SessionId, TerminalName>,
    live: LiveTerminals,
    gone: BTreeSet<PathBuf>,
    unreachable: BTreeMap<PathBuf, String>,
    resolved: BTreeMap<PathBuf, PathBuf>,
    /// Whose each directory is, as the host last said.
    places: BTreeMap<PathBuf, Place>,
    pending: BTreeMap<Ticket, Pending>,
}

/// What names one request, from when it is asked until it is answered. The edge hands it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ticket(pub u64);

/// What the machine sees of the sessions now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sight {
    /// The terminals that are alive, when they could be listed.
    pub live: LiveTerminals,
    /// The directories of sessions that are no more.
    pub gone: BTreeSet<PathBuf>,
    /// The directories of sessions that cannot be looked at now, each with why: they may be there still.
    pub unreachable: BTreeMap<PathBuf, String>,
    /// The directories of sessions that have a symbolic link in them, each with what it is without.
    pub resolved: BTreeMap<PathBuf, PathBuf>,
}

/// The terminals that are alive, as far as the machine could list them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveTerminals {
    /// These, and no others.
    Listed(BTreeMap<TerminalName, LiveTerminal>),
    /// They could not be listed: whether one is alive is not known.
    NotListed { reason: String },
}

impl Default for LiveTerminals {
    fn default() -> Self {
        Self::Listed(BTreeMap::new())
    }
}

impl LiveTerminals {
    /// Whether `name` is alive, when that is known.
    fn knows(&self, name: &TerminalName) -> Option<bool> {
        match self {
            Self::Listed(live) => Some(live.contains_key(name)),
            Self::NotListed { .. } => None,
        }
    }

    /// Whether `name` may be alive: it is, or it is not known.
    fn may_have(&self, name: &TerminalName) -> bool {
        self.knows(name) != Some(false)
    }
}

/// Everything that can happen to the sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// What the store keeps, read whole. It replaces what was there.
    Loaded { sessions: Vec<Session> },
    /// What the machine sees now. It replaces what it saw.
    Seen { sight: Sight },
    /// Whose each directory is: the workspaces of this machine and the homes of its Komrades, whole.
    /// It replaces what was stated. A session in one of them, or below it, that has no place of its own is there.
    PlacesStated { places: BTreeMap<PathBuf, Place> },
    /// Someone asks something, under a ticket of their own.
    Asked { ticket: Ticket, request: Request },
    /// How keeping a record went.
    Saved {
        ticket: Ticket,
        result: Result<(), SessionStoreError>,
    },
    /// How removing a record went.
    Removed {
        ticket: Ticket,
        result: Result<(), SessionStoreError>,
    },
    /// How starting a terminal went.
    Started {
        ticket: Ticket,
        result: Result<(), StartTerminalError>,
    },
    /// How showing a terminal went.
    Shown {
        ticket: Ticket,
        result: Result<(), SeatError>,
    },
    /// How renaming a terminal went.
    Renamed {
        ticket: Ticket,
        result: Result<(), RenameTerminalError>,
    },
    /// How ending a terminal went.
    Ended {
        ticket: Ticket,
        result: Result<(), EndTerminalError>,
    },
}

/// What can be asked of the sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Show the one session that `query` matches, starting its terminal again first when it is down.
    Open { query: String, how: Show },
    /// Start the terminal of the session `id` again when it is down, and then show it, or not at all.
    OpenSession {
        id: SessionId,
        show: Option<Show>,
        /// What my shell runs first in a terminal that starts again.
        first: Option<String>,
    },
    /// Show the terminal `name`, whoever started it.
    OpenTerminal { name: TerminalName, how: Show },
    /// Show my shell in `directory` that is no session, or not at all: of several one that is marked as that
    /// directory's before one that I started there by hand, and of those the one that was active last. A new one when
    /// there is none.
    OpenShell {
        /// Without a symbolic link in it.
        directory: PathBuf,
        /// What a new one can be called, the first that is free. When none is, the last gets a number.
        names: Vec<TerminalName>,
        show: Option<Show>,
    },
    /// End the shells that komrade started in `directory`, which is gone, and that are no session.
    /// One that I started there by hand goes on.
    EndShells {
        /// Without a symbolic link in it.
        directory: PathBuf,
    },
    /// Start a session in a directory.
    Start(Box<StartSession>),
    /// Give a session another name in its place, and its terminal the name that follows.
    Rename { id: SessionId, name: SessionName },
    /// Name a session the main one of its workspace, in place of the one that it is now.
    SetMain { id: SessionId },
    /// End a session: its terminal first, and then its record.
    End {
        id: SessionId,
        caller: Caller,
        asked_by: AskedBy,
    },
    /// Forget sessions, and end their terminals first.
    Forget {
        ids: Vec<SessionId>,
        asked_by: AskedBy,
    },
    /// End every session of `workspace`: each terminal first, and then its record.
    ///
    /// None ends while one of them is `held_back`, because its agent works and nobody agreed to cut that off.
    /// The directories `going` go next. So none ends while a session that is not one of its own is in one of them,
    /// as in a worktree that was made for that session, and it stops at the first terminal that does not end.
    /// A terminal that I started there by hand is no session of the workspace's, and goes on.
    /// The session that `caller` is in ends last, and its clients go to the lobby right before that.
    EndAllOf {
        workspace: WorkspaceAddress,
        going: Vec<PathBuf>,
        held_back: BTreeSet<SessionId>,
        caller: Caller,
        asked_by: AskedBy,
    },
    /// Keep the place of each session that is in one by its directory alone. Its terminal keeps its name.
    /// One that cannot be kept keeps none of the others from it.
    KeepPlaces,
    /// Let go of who started a session, so it lives on as a plain one.
    Orphan { id: SessionId },
    /// Keep which conversation the agent of a session was in last.
    KeepConversation {
        id: SessionId,
        conversation: Conversation,
    },
}

/// What a session that starts is called, and where it lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Called {
    /// What its terminal is, which is named after the directory: `fix-login`. It has no name of its own.
    /// For a worktree that was made for the session, until those go with the old factory.
    AfterDirectory,
    /// `name` in `place`, or `terminal` when none is given, with a number when it is taken: `claude-2`.
    /// A free session in the directory of a workspace is one of that workspace.
    In {
        place: Place,
        name: Option<SessionName>,
    },
}

/// A session to start, with its terminal: my shell in `directory`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartSession {
    pub id: SessionId,
    pub called: Called,
    pub directory: PathBuf,
    /// The branch of the worktree that was made for it, or nothing when it is handed its directory.
    pub branch: String,
    pub prompt: String,
    pub source_path: Option<PathBuf>,
    pub source_branch: Option<String>,
    pub owner: Option<Owner>,
    /// What my shell runs first. It is not kept.
    pub first: Option<String>,
    /// How to show it once it runs, or not at all.
    pub show: Option<Show>,
    pub asked_by: AskedBy,
}

/// Where whoever asks to end a session is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Caller {
    /// In no terminal, or one that cannot be named.
    #[default]
    Elsewhere,
    /// In the terminal `terminal`, at `now` where they are.
    /// When that is the terminal that ends, its clients go to `lobby` first, so that the window stays open.
    InSession {
        terminal: TerminalName,
        lobby: Lobby,
        now: DateTime<FixedOffset>,
    },
}

/// Everything the sessions want done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Keep this record. [`Input::Saved`] says how it went.
    Save { ticket: Ticket, session: Session },
    /// Keep `place` in the record of `id`, when it still has one, and the name it is `renamed` to when another session
    /// there has its own. [`Input::Saved`] says how it went.
    SavePlace {
        ticket: Ticket,
        id: SessionId,
        place: Place,
        renamed: Option<SessionName>,
    },
    /// Remove the record of `id`. [`Input::Removed`] says how it went.
    Remove { ticket: Ticket, id: SessionId },
    /// Start a terminal. [`Input::Started`] says how it went.
    Start {
        ticket: Ticket,
        start: StartTerminal,
    },
    /// Show a terminal. [`Input::Shown`] says how it went.
    Show {
        ticket: Ticket,
        name: TerminalName,
        how: Show,
    },
    /// Give the terminal of the session `of` another name. [`Input::Renamed`] says how it went.
    Rename {
        ticket: Ticket,
        of: SessionId,
        from: TerminalName,
        to: TerminalName,
    },
    /// End a terminal. [`Input::Ended`] says how it went.
    End { ticket: Ticket, name: TerminalName },
    /// Send the clients of a terminal to the lobby. Nothing comes back: when it fails, the clients close with the
    /// terminal, as they would without a lobby.
    EnterLobby(EnterLobby),
    /// The answer to the request of `ticket`, which is done.
    Answer { ticket: Ticket, answer: Answer },
    /// Something happened to a session.
    Event(SessionsEvent),
    /// An input under `ticket` that no request waits for.
    Unexpected { ticket: Ticket },
}

/// Sending the clients of `from` to the lobby: start the lobby when `start` says so, announce `bulletin` there, and
/// send the clients over, in that order. `start` is there when the lobby is not known to run: a lobby that does not
/// start may run already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnterLobby {
    pub from: TerminalName,
    pub lobby: TerminalName,
    pub start: Option<StartTerminal>,
    pub bulletin: Bulletin,
}

/// The answer to a request, one kind for each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Opened(Result<Opened, OpenSessionError>),
    TerminalOpened(Result<(), OpenTerminalError>),
    ShellOpened(Result<OpenedShell, OpenShellError>),
    ShellsEnded(Result<(), EndShellsError>),
    Started(Result<Session, StartSessionError>),
    Renamed(Result<Session, RenameSessionError>),
    MainNamed(Result<Session, SetMainSessionError>),
    Ended(Result<Session, EndSessionError>),
    Forgotten(Result<Vec<Session>, ForgetSessionsError>),
    /// Every session that ended.
    EndedAll(Result<Vec<Session>, EndAllError>),
    PlacesKept(Result<(), KeepPlacesError>),
    Orphaned(Result<Session, OrphanSessionError>),
    ConversationKept(Result<(), KeepConversationError>),
    /// The request was not taken.
    Refused(RefusedRequest),
}

/// Why a request was not taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RefusedRequest {
    #[error("another request is under way under the ticket {}", ticket.0)]
    TicketTaken { ticket: Ticket },
}

/// A shell that is no session, and how it was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenedShell {
    /// It ran, and is shown when that was asked.
    Ran { terminal: TerminalName },
    /// There was none, and it was started.
    Started { terminal: TerminalName },
}

impl OpenedShell {
    pub fn terminal(&self) -> &TerminalName {
        match self {
            Self::Ran { terminal } | Self::Started { terminal } => terminal,
        }
    }
}

/// A session that was opened, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    /// Its terminal ran, and is shown when that was asked.
    Shown { session: Session },
    /// Its terminal was down, and was started again first.
    Restarted { session: Session },
}

impl Opened {
    pub fn session(&self) -> &Session {
        match self {
            Self::Shown { session } | Self::Restarted { session } => session,
        }
    }

    pub fn into_session(self) -> Session {
        match self {
            Self::Shown { session } | Self::Restarted { session } => session,
        }
    }
}

/// What the sessions say happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionsEvent {
    /// It started, with the address it has then. One in no workspace has none, and may get one later, which
    /// [`SessionsPlaced`](Self::SessionsPlaced) says.
    SessionStarted {
        session: Session,
        address: Option<SessionAddress>,
        asked_by: AskedBy,
    },
    /// It is forgotten, and this is the address it had. Whoever hears it cannot work that out: its record is gone.
    SessionEnded {
        session: Session,
        address: Option<SessionAddress>,
        asked_by: AskedBy,
    },
    /// Another conversation of its agent is kept with it, so it may be the main session of its workspace now.
    ConversationKept { id: SessionId },
    /// I named it the main session of the workspace in its address.
    MainSessionNamed {
        session: Session,
        address: SessionAddress,
    },
    /// The records of others cannot be read than before: one became unreadable, or can be read again. So another session may
    /// be the main one of its workspace.
    RecordsReadable,
    /// These are in another place now, and so have another address. It is not kept yet of each of them.
    SessionsPlaced { ids: Vec<SessionId> },
    /// Its agent stopped, waits for me or is gone, with the address that it has now. What its agent did before the
    /// daemon started is not said, and neither is that an agent works or that I looked at what it finished.
    SessionStatusChanged {
        session: Session,
        address: Option<SessionAddress>,
        change: AgentStatusChange,
    },
}

/// How the terminal of a session stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalState {
    /// Its terminal runs.
    Live,
    /// Its terminal is gone, and its directory is there: opening it starts it again.
    Down,
    /// Its directory is gone.
    Gone,
    /// Its terminal is gone, and whether its directory is there is not known: its disk may be missing.
    Unreachable,
    /// Its directory is there, or may be, and whether its terminal runs is not known: the terminals could not be listed.
    Unknown,
}

/// A terminal that is no session's: one that I started by hand, or the shell that komrade opened in a directory. Nothing
/// is kept of it, and it is named as its terminal is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundTerminal {
    pub terminal: TerminalName,
    pub directory: PathBuf,
    /// Whose its directory is. One in no workspace and in no home of a Komrade is [`Place::Free`].
    pub place: Place,
    pub started_by: StartedBy,
    /// Whether it is the shell that is opened in its directory ([`Request::OpenShell`]).
    pub is_shell: bool,
    pub attached: bool,
    pub windows: Vec<TerminalWindow>,
}

/// Why no one session matches a query.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FindSessionError {
    #[error("no session matches `{query}`")]
    NotFound { query: String },
    #[error("{} sessions match `{query}`", sessions.len())]
    Ambiguous {
        query: String,
        sessions: Vec<Session>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenSessionError {
    #[error("no one session is opened: {error}")]
    Unmatched { error: FindSessionError },
    #[error("whether the terminal `{name}` runs is not known: {reason}")]
    TerminalsNotListed { name: TerminalName, reason: String },
    #[error("the directory of the session `{id}` is gone: `{}`", path.display())]
    Gone { id: SessionId, path: PathBuf },
    #[error("the directory of the session `{id}` cannot be reached: {reason}")]
    Unreachable {
        id: SessionId,
        path: PathBuf,
        reason: String,
    },
    #[error("the terminal `{name}` was down and could not be started again: {reason}")]
    NotRestarted { name: TerminalName, reason: String },
    /// The terminal was down, and may run again.
    #[error("whether the terminal `{name}` started is not known: {reason}")]
    StartUnclear { name: TerminalName, reason: String },
    #[error(
        "the terminal `{name}` was started again, and the session that names it could not be kept: {reason}"
    )]
    RestartedNotKept {
        name: TerminalName,
        reason: String,
        session: Box<Session>,
    },
    #[error("the terminal `{name}` could not be shown: {reason}")]
    NotShown {
        name: TerminalName,
        how: Show,
        reason: String,
    },
}

/// Why a terminal was not shown.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenTerminalError {
    #[error("no terminal is called `{name}`")]
    NotThere { name: TerminalName },
    #[error("whether the terminal `{name}` runs is not known: {reason}")]
    TerminalsNotListed { name: TerminalName, reason: String },
    #[error("the terminal `{name}` could not be shown: {reason}")]
    NotShown { name: TerminalName, reason: String },
}

/// Why a shell that is no session was not opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenShellError {
    #[error("the terminals could not be listed to find the shell: {reason}")]
    TerminalsNotListed { reason: String },
    #[error("the terminal `{name}` could not be started: {reason}")]
    NotStarted { name: TerminalName, reason: String },
    /// It may run.
    #[error("whether the terminal `{name}` started is not known: {reason}")]
    StartUnclear { name: TerminalName, reason: String },
    #[error("the terminal `{name}` could not be shown: {reason}")]
    NotShown { name: TerminalName, reason: String },
}

/// Why the shells in a directory may still run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EndShellsError {
    #[error("the terminals could not be listed to find the shells: {reason}")]
    TerminalsNotListed { reason: String },
    #[error("the terminal `{name}` did not end: {reason}")]
    NotEnded { name: TerminalName, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartSessionError {
    #[error("the terminals could not be listed to name the new one: {reason}")]
    TerminalsNotListed { reason: String },
    #[error("the session could not be kept: {reason}")]
    NotSaved { reason: String },
    #[error("the terminal `{name}` could not be started: {reason}")]
    NotStarted { name: TerminalName, reason: String },
    /// It may run. The session is kept, so it is on the list with its terminal when that is there.
    #[error("whether the terminal `{name}` started is not known: {reason}")]
    StartUnclear { name: TerminalName, reason: String },
    #[error("the terminal `{name}` could not be shown: {reason}")]
    NotShown { name: TerminalName, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenameSessionError {
    #[error("no session has the ID `{id}`")]
    UnknownSession { id: SessionId },
    /// Another session of its place has the name, or another terminal has the one that follows from it.
    #[error("the name `{name}` is taken: the terminal `{terminal}` would have it")]
    NameTaken {
        name: SessionName,
        terminal: TerminalName,
    },
    #[error("the terminals could not be listed to rename one: {reason}")]
    TerminalsNotListed { reason: String },
    #[error("the terminal `{terminal}` could not be renamed: {reason}")]
    TerminalNotRenamed {
        terminal: TerminalName,
        reason: String,
    },
    /// It may have its new name. The session keeps the old one, and still has its terminal: it can be renamed again.
    #[error("whether the terminal `{terminal}` was renamed is not known: {reason}")]
    RenameUnclear {
        terminal: TerminalName,
        reason: String,
    },
    #[error("the session `{id}` could not be kept under its new name: {reason}")]
    NotSaved { id: SessionId, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EndSessionError {
    #[error("no session has the ID `{id}`")]
    UnknownSession { id: SessionId },
    /// Its terminal ended, and the session is kept, so it can be ended again.
    #[error("the session `{id}` could not be forgotten: {reason}")]
    NotForgotten { id: SessionId, reason: String },
    /// The session is kept, so it can be ended again.
    #[error("the terminal `{name}` did not end, so its session stays: {reason}")]
    TerminalLeft { name: TerminalName, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgetSessionsError {
    #[error("no session has the ID `{id}`")]
    UnknownSession { id: SessionId },
    /// The sessions of `forgotten` went before `id` failed, and those after it were not tried.
    #[error("the session `{id}` could not be forgotten, after {} that were: {reason}", forgotten.len())]
    NotForgotten {
        id: SessionId,
        forgotten: Vec<SessionId>,
        reason: String,
    },
    /// The same, when the terminal of a session did not end: that session is kept.
    #[error("the terminal `{name}` did not end, so its session stays, after {} that were forgotten: {reason}", forgotten.len())]
    TerminalLeft {
        name: TerminalName,
        forgotten: Vec<SessionId>,
        reason: String,
    },
}

/// Why not every session of a workspace ended. Those that did before are gone, and the others were not tried.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EndAllError {
    #[error(
        "sessions that are not part of the workspace would lose their directory with it, so end them first: {}",
        listed(sessions)
    )]
    OthersInside { sessions: Vec<Session> },
    #[error(
        "agents work in sessions that were not agreed to end: {}",
        listed(sessions)
    )]
    HeldBack { sessions: Vec<Session> },
    #[error("the terminals could not be listed to end those of the workspace: {reason}")]
    TerminalsNotListed { reason: String },
    #[error("the terminal `{name}` did not end: {reason}")]
    TerminalLeft { name: TerminalName, reason: String },
    #[error("the session `{id}` could not be forgotten: {reason}")]
    NotForgotten { id: SessionId, reason: String },
}

impl EndAllError {
    /// Whether every session is as it was. Otherwise some may have ended by then.
    pub fn ended_nothing(&self) -> bool {
        match self {
            Self::OthersInside { .. } | Self::HeldBack { .. } | Self::TerminalsNotListed { .. } => {
                true
            }
            Self::TerminalLeft { .. } | Self::NotForgotten { .. } => false,
        }
    }
}

/// Each of `sessions` by its terminal, with its directory.
fn listed(sessions: &[Session]) -> String {
    let each: Vec<_> = sessions
        .iter()
        .map(|session| format!("`{}` in `{}`", session.terminal(), session.path.display()))
        .collect();
    each.join(", ")
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeepPlacesError {
    /// Every other session keeps its place.
    #[error("{}", not_kept(sessions))]
    NotSaved { sessions: Vec<PlaceNotKept> },
}

/// A session that is in its place by its directory alone, because that could not be kept: `reason` says why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceNotKept {
    /// With the place it was to keep.
    pub session: Session,
    pub reason: String,
}

fn not_kept(sessions: &[PlaceNotKept]) -> String {
    let each: Vec<_> = sessions
        .iter()
        .map(|it| {
            let (id, reason) = (&it.session.id, &it.reason);
            format!("the place of the session `{id}` could not be kept: {reason}")
        })
        .collect();
    each.join("; ")
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OrphanSessionError {
    #[error("no session has the ID `{id}`")]
    UnknownSession { id: SessionId },
    #[error("the session `{id}` could not be kept: {reason}")]
    NotSaved { id: SessionId, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SetMainSessionError {
    #[error("no session has the ID `{id}`")]
    UnknownSession { id: SessionId },
    #[error("the session `{id}` has no address in a workspace")]
    InNoWorkspace { id: SessionId },
    #[error("the session `{id}` could not be kept: {reason}")]
    NotSaved { id: SessionId, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeepConversationError {
    #[error("no session has the ID `{id}`")]
    UnknownSession { id: SessionId },
    #[error("the session `{id}` could not be kept: {reason}")]
    NotSaved { id: SessionId, reason: String },
}

/// What a request comes to when it is asked: steps to take, or an answer at once.
enum Plan {
    Steps(Box<Pending>),
    Answer(Box<Answer>),
}

impl Plan {
    fn steps(pending: Pending) -> Self {
        Self::Steps(Box::new(pending))
    }

    fn answer(answer: Answer) -> Self {
        Self::Answer(Box::new(answer))
    }
}

/// A request that is under way: what it is about, and the steps that are left.
#[derive(Debug)]
struct Pending {
    about: About,
    current: Option<Step>,
    steps: VecDeque<Step>,
}

/// What a request is about, which its answer and its errors are made from.
#[derive(Debug)]
enum About {
    Open {
        opened: Opened,
    },
    /// The same for one whose terminal starts under a name that the store does not have for it. That is kept first: a
    /// terminal that starts late is then found as the session's, and no second one starts.
    OpenUnderNewName {
        opened: Opened,
    },
    OpenTerminal {
        name: TerminalName,
    },
    OpenShell {
        opened: OpenedShell,
    },
    EndShells,
    Start(Addressed),
    Rename {
        session: Session,
        /// The name that its terminal had.
        from: TerminalName,
    },
    /// The session could not be kept under its new name, and its terminal gets the old one back.
    RenameUndone {
        id: SessionId,
        reason: String,
    },
    End(Addressed),
    /// The sessions forgotten so far.
    Forget {
        forgotten: Vec<Addressed>,
    },
    /// The sessions of a workspace that ended so far.
    EndAll {
        ended: Vec<Addressed>,
    },
    KeepPlaces {
        moved: Vec<SessionId>,
        /// Those whose places could not be kept so far.
        not_kept: Vec<PlaceNotKept>,
    },
    Orphan {
        session: Session,
    },
    SetMain {
        session: Session,
        address: SessionAddress,
    },
    KeepConversation {
        id: SessionId,
    },
}

/// A session with the address it has as its request is planned: once its record is gone, another one may have its name.
#[derive(Debug, Clone)]
struct Addressed {
    session: Session,
    address: Option<SessionAddress>,
    asked_by: AskedBy,
}

#[derive(Debug, Clone)]
enum Step {
    Save(Session),
    /// Keep the place of the session, and its name when it is `renamed`, and change nothing else of its record.
    SavePlace {
        session: Session,
        renamed: Option<SessionName>,
    },
    Remove(Addressed),
    Start(StartTerminal),
    Show(TerminalName, Show),
    Rename {
        of: SessionId,
        from: TerminalName,
        to: TerminalName,
    },
    End(TerminalName),
    EnterLobby(EnterLobby),
}

impl Sessions {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes one input, and returns what should happen, in order.
    pub fn handle(&mut self, input: Input, now: DateTime<Utc>) -> Vec<Output> {
        match input {
            Input::Loaded { sessions } => {
                self.records = sessions;
                self.kept_terminals.clear();
                self.records
                    .sort_by_key(|session| std::cmp::Reverse(session.created_at));
                self.find_renamed();
                Vec::new()
            }
            Input::Seen { sight } => {
                self.live = sight.live;
                self.gone = sight.gone;
                self.unreachable = sight.unreachable;
                self.resolved = sight.resolved;
                self.find_renamed();
                Vec::new()
            }
            Input::PlacesStated { places } => {
                self.places = places;
                Vec::new()
            }
            Input::Asked { ticket, request } => self.asked(ticket, request, now),
            Input::Saved { ticket, result } => {
                self.carried(ticket, Done::Saved, result.map_err(|e| e.reason))
            }
            Input::Removed { ticket, result } => {
                self.carried(ticket, Done::Removed, result.map_err(|e| e.reason))
            }
            Input::Started { ticket, result } => {
                let result = result.map_err(|error| match error {
                    StartTerminalError::NotStarted { reason, .. } => NotCarried::failed(reason),
                    StartTerminalError::Unclear { reason, .. } => NotCarried {
                        how: HowFar::Unclear,
                        reason,
                    },
                });
                self.went(ticket, Done::Started, result)
            }
            Input::Shown { ticket, result } => {
                self.carried(ticket, Done::Shown, result.map_err(|e| e.to_string()))
            }
            Input::Renamed { ticket, result } => {
                let result = result.map_err(|error| match error {
                    RenameTerminalError::NotRenamed { reason, .. } => NotCarried::failed(reason),
                    RenameTerminalError::Unclear { reason, .. } => NotCarried {
                        how: HowFar::Unclear,
                        reason,
                    },
                });
                self.went(ticket, Done::Renamed, result)
            }
            Input::Ended { ticket, result } => {
                self.carried(ticket, Done::Ended, result.map_err(|e| e.reason))
            }
        }
    }

    /// Every session, the newest first.
    pub fn records(&self) -> &[Session] {
        &self.records
    }

    /// The one session that `query` matches: by its ID or the start of it, its directory, its branch, or the words
    /// of its prompt, in that order.
    pub fn find(&self, query: &str) -> Result<&Session, FindSessionError> {
        match self.records.find_matches(query).as_slice() {
            [] => Err(FindSessionError::NotFound {
                query: query.to_owned(),
            }),
            [session] => Ok(session),
            several => Err(FindSessionError::Ambiguous {
                query: query.to_owned(),
                sessions: several.iter().map(|session| (*session).clone()).collect(),
            }),
        }
    }

    /// How the terminal of `session` stands.
    pub fn state_of(&self, session: &Session) -> TerminalState {
        if self.gone.contains(&session.path) {
            return TerminalState::Gone;
        }
        match self.live.knows(&session.terminal()) {
            Some(true) => TerminalState::Live,
            Some(false) if self.unreachable.contains_key(&session.path) => {
                TerminalState::Unreachable
            }
            Some(false) => TerminalState::Down,
            None => TerminalState::Unknown,
        }
    }

    /// Whether the directory of `session` is there to work in: neither gone, nor out of reach.
    pub fn reaches_directory_of(&self, session: &Session) -> bool {
        !self.gone.contains(&session.path) && !self.unreachable.contains_key(&session.path)
    }

    /// Where `session` lives: where its record says, or whose its directory is when the record says nothing.
    ///
    /// The record says nothing of a free session, and of one that an older komrade wrote again, which drops the
    /// place. So a session is one of a workspace as soon as its directory is, and stays one whoever writes it.
    ///
    /// A worktree that was made for a session is one of a workspace when it was adopted itself, and not when it is
    /// somewhere in the directory of another.
    pub fn place_of(&self, session: &Session) -> Place {
        match &session.place {
            Place::Free if session.made_worktree() => self
                .places
                .get(self.directory_of(session))
                .cloned()
                .unwrap_or_default(),
            Place::Free => self.place_at(self.directory_of(session)),
            place => place.clone(),
        }
    }

    /// The directory of `session`, with every symbolic link in it followed.
    fn directory_of<'a>(&'a self, session: &'a Session) -> &'a Path {
        self.resolved.get(&session.path).unwrap_or(&session.path)
    }

    /// Whether removing `session` removes its directory too: a worktree that was made for it, and that no workspace
    /// has, by its record or by what was stated.
    pub fn takes_worktree_along(&self, session: &Session) -> bool {
        session.made_worktree() && self.place_of(session) == Place::Free
    }

    /// Whether `session` has no directory to run in: it is gone, or it cannot be reached and nothing runs there.
    fn has_no_directory(&self, session: &Session) -> bool {
        matches!(
            self.state_of(session),
            TerminalState::Gone | TerminalState::Unreachable
        )
    }

    /// The other sessions in the worktree that goes with `session`. They lose their directory when it is removed.
    pub fn guests_of(&self, session: &Session) -> Vec<&Session> {
        if !self.takes_worktree_along(session) {
            return Vec::new();
        }
        let mut guests = self.guests_in(self.directory_of(session));
        guests.extend(self.others_with_the_worktree_of(session));
        guests
    }

    /// The other sessions that the same worktree was made for, as when I removed it by hand and made it again. It is the
    /// one of the newest of them: an older one that does not run holds up nothing, so that one of them can be removed. One
    /// that has the name of the terminal of `session`, as two could before, does not run either: it is that of `session`.
    fn others_with_the_worktree_of(&self, session: &Session) -> Vec<&Session> {
        let made = (session.created_at, &session.id);
        self.records
            .iter()
            .filter(|other| other.id != session.id && self.takes_worktree_along(other))
            .filter(|other| self.directory_of(other) == self.directory_of(session))
            .filter(|other| {
                let terminal = other.terminal();
                let may_run = terminal != session.terminal() && self.live.may_have(&terminal);
                (other.created_at, &other.id) > made || may_run
            })
            .collect()
    }

    /// The sessions in `directory`, or in one in it, that is there and does not go with them.
    /// No symbolic link is in `directory`.
    pub fn guests_in(&self, directory: &Path) -> Vec<&Session> {
        self.records
            .iter()
            .filter(|session| !self.takes_worktree_along(session))
            .filter(|session| !self.has_no_directory(session))
            .filter(|session| self.directory_of(session).starts_with(directory))
            .collect()
    }

    /// What `session` is called in its place: its name, or what its terminal is called when it has none.
    pub fn name_of(&self, session: &Session) -> String {
        self.own_name_of(session).map_or_else(
            || session.terminal().as_str().to_owned(),
            |name| name.as_str().to_owned(),
        )
    }

    /// What every session is called now, and which one is the main one of each workspace, of those with an address there: the
    /// one that I named last, and else the one that an agent ran in first. Those of the `kept` that are not among the
    /// records could not be read.
    pub fn addresses(&self, mut kept: BTreeSet<SessionId>) -> SessionAddresses {
        let mut addresses = SessionAddresses::default();
        let mut in_order: Vec<_> = self.records.iter().collect();
        in_order.sort_by_key(|it| {
            let first = (Reverse(it.main_since), it.had_an_agent_since());
            (first, it.created_at, &it.id)
        });
        for session in in_order {
            let address = self.address_of(session);
            if let Some(address) = &address
                && (session.main_since.is_some() || session.had_an_agent_since().is_some())
            {
                let mains = &mut addresses.mains;
                mains
                    .entry(address.workspace.clone())
                    .or_insert_with(|| session.id.clone());
            }
            kept.remove(&session.id);
            addresses.of.insert(session.id.clone(), address);
        }
        addresses.not_read = kept;
        addresses
    }

    /// The address of `session` as it is now, by the name it is listed under, which no other session has. One that is in
    /// no workspace has none, and neither has one that was given no name while its terminal has one that no address can
    /// hold. When another session there was given the name, one that was given none has no address, and one that comes
    /// into the workspace has none until its place is kept, with a name of its own.
    pub fn address_of(&self, session: &Session) -> Option<SessionAddress> {
        let place = self.place_of(session);
        let is_anothers = |name: &SessionName| {
            self.records.iter().any(|other| {
                other.id != session.id
                    && self.own_name_of(other).as_ref() == Some(name)
                    && self.place_of(other) == place
            })
        };
        let name = match self.own_name_of(session) {
            Some(name) if session.place == place => name,
            Some(name) => (!is_anothers(&name)).then_some(name)?,
            None => {
                let called = SessionName::new(session.terminal().as_str()).ok()?;
                (!is_anothers(&called)).then_some(called)?
            }
        };
        let Place::Workspace { workspace } = place else {
            return None;
        };
        Some(SessionAddress {
            session: name,
            workspace,
        })
    }

    /// The terminals that are no session's, by name. The lobby is none.
    ///
    /// `None` when the terminals could not be listed: that says nothing of what runs.
    pub fn found(&self) -> Option<Vec<FoundTerminal>> {
        let LiveTerminals::Listed(live) = &self.live else {
            return None;
        };
        let found = live
            .iter()
            .filter(|(name, _)| self.is_no_session(name))
            .map(|(name, terminal)| FoundTerminal {
                terminal: name.clone(),
                directory: terminal.directory.clone(),
                place: self.place_at(&terminal.directory),
                started_by: terminal.started_by,
                is_shell: self
                    .shell_in(live, &terminal.directory)
                    .is_some_and(|(shell, _)| shell == name),
                attached: terminal.attached,
                windows: terminal.windows.clone(),
            })
            .collect();
        Some(found)
    }

    /// The shell of `directory`, when one runs there: the one that is marked as that, and else the one last used.
    fn shell_in<'a>(
        &self,
        live: &'a BTreeMap<TerminalName, LiveTerminal>,
        directory: &Path,
    ) -> Option<(&'a TerminalName, &'a LiveTerminal)> {
        live.iter()
            .filter(|(name, terminal)| terminal.directory == directory && self.is_no_session(name))
            .max_by_key(|(_, terminal)| (terminal.is_marked, terminal.last_active))
    }

    /// Whose `directory` is: that of the nearest directory above it, or itself, that was stated.
    fn place_at(&self, directory: &Path) -> Place {
        directory
            .ancestors()
            .find_map(|above| self.places.get(above))
            .cloned()
            .unwrap_or_default()
    }

    /// The name that `session` was given, also when an older komrade dropped it from the record: its terminal then
    /// still has the one that follows from its place and its name.
    fn own_name_of(&self, session: &Session) -> Option<SessionName> {
        session
            .name
            .clone()
            .or_else(|| self.place_of(session).name_of(&session.terminal()))
    }

    /// `wanted`, or the first of `<wanted>-2`, `<wanted>-3`, … that no other session of `place` than `but` has, and
    /// whose terminal no other one is called.
    fn free_name(
        &self,
        place: &Place,
        wanted: &SessionName,
        but: Option<&SessionId>,
    ) -> SessionName {
        (1_u32..)
            .map(|number| numbered(wanted, number))
            .find(|name| !self.is_taken(place, name, but))
            .expect("finitely many sessions leave a number free")
    }

    /// Whether another session than `but` is listed as `name` in `place`, or a terminal has the one that follows from it.
    /// The lobby's is taken, also while no lobby runs.
    fn is_taken(&self, place: &Place, name: &SessionName, but: Option<&SessionId>) -> bool {
        let terminal = place.terminal_of(name);
        if terminal == Lobby::name() {
            return true;
        }
        let own = but.and_then(|id| self.record(id)).map(Session::terminal);
        let is_anothers = self
            .records
            .iter()
            .filter(|session| Some(&session.id) != but)
            .any(|session| {
                session.terminal() == terminal
                    || (self.name_of(session) == name.as_str() && self.place_of(session) == *place)
            });
        let mut kept = self.kept_terminals.iter();
        let is_kept = kept.any(|(id, kept)| Some(id) != but && *kept == terminal);
        is_anothers
            || is_kept
            || (self.live.knows(&terminal) == Some(true) && own.as_ref() != Some(&terminal))
    }

    /// The session that `owner` started, when it has a directory: one that is gone, or that cannot be reached while
    /// nothing runs there, is none to go on in.
    pub fn by_owner(&self, owner: &Owner) -> Option<&Session> {
        self.records.iter().find(|session| {
            session.owner.as_ref() == Some(owner) && !self.has_no_directory(session)
        })
    }

    /// The sessions that are part of `workspace`: those that end with it.
    pub fn part_of(&self, workspace: &WorkspaceAddress) -> impl Iterator<Item = &Session> + Clone {
        let place = Place::Workspace {
            workspace: workspace.clone(),
        };
        let records = self.records.iter();
        records.filter(move |session| self.place_of(session) == place)
    }

    /// The session whose terminal is `name`.
    pub fn of_terminal(&self, name: &TerminalName) -> Option<&Session> {
        self.records
            .iter()
            .find(|session| &session.terminal() == name)
    }

    /// The sessions whose directory is gone.
    pub fn gone(&self) -> Vec<&Session> {
        self.records
            .iter()
            .filter(|session| self.state_of(session) == TerminalState::Gone)
            .collect()
    }

    fn asked(&mut self, ticket: Ticket, request: Request, now: DateTime<Utc>) -> Vec<Output> {
        if self.pending.contains_key(&ticket) {
            return vec![Output::Answer {
                ticket,
                answer: Answer::Refused(RefusedRequest::TicketTaken { ticket }),
            }];
        }
        let planned = match request {
            Request::Open { query, how } => match self.find(&query) {
                Ok(session) => self.open(session.clone(), Some(how), None),
                Err(error) => {
                    Plan::answer(Answer::Opened(Err(OpenSessionError::Unmatched { error })))
                }
            },
            Request::OpenSession { id, show, first } => match self.record(&id) {
                Some(session) => self.open(session.clone(), show, first),
                None => Plan::answer(Answer::Opened(Err(OpenSessionError::Unmatched {
                    error: FindSessionError::NotFound {
                        query: id.to_string(),
                    },
                }))),
            },
            Request::OpenTerminal { name, how } => self.open_terminal(name, how),
            Request::OpenShell {
                directory,
                names,
                show,
            } => self.open_shell(directory, &names, show),
            Request::EndShells { directory } => self.end_shells(&directory),
            Request::Start(start) => self.start(*start, now),
            Request::SetMain { id } => self.set_main(id, now),
            Request::Rename { id, name } => self.rename(&id, name),
            Request::End {
                id,
                caller,
                asked_by,
            } => self.end(&id, &caller, &asked_by),
            Request::Forget { ids, asked_by } => self.forget(&ids, &asked_by),
            Request::EndAllOf {
                workspace,
                going,
                held_back,
                caller,
                asked_by,
            } => self.end_all_of(workspace, &going, &held_back, &caller, &asked_by),
            Request::KeepPlaces => self.keep_places(),
            Request::Orphan { id } => self.orphan(&id),
            Request::KeepConversation { id, conversation } => {
                self.keep_conversation(id, conversation, now)
            }
        };
        match planned {
            Plan::Steps(pending) => {
                self.pending.insert(ticket, *pending);
                self.advance(ticket)
            }
            Plan::Answer(answer) => vec![Output::Answer {
                ticket,
                answer: *answer,
            }],
        }
    }

    fn open(&self, session: Session, show: Option<Show>, first: Option<String>) -> Plan {
        let name = session.terminal();
        match self.state_of(&session) {
            TerminalState::Gone => Plan::answer(Answer::Opened(Err(OpenSessionError::Gone {
                id: session.id,
                path: session.path,
            }))),
            TerminalState::Unreachable => {
                let reason = self.unreachable.get(&session.path).cloned();
                Plan::answer(Answer::Opened(Err(OpenSessionError::Unreachable {
                    id: session.id,
                    path: session.path,
                    reason: reason.unwrap_or_default(),
                })))
            }
            TerminalState::Unknown => {
                let reason = self.not_listed().unwrap_or_default();
                Plan::answer(Answer::Opened(Err(OpenSessionError::TerminalsNotListed {
                    name,
                    reason,
                })))
            }
            TerminalState::Live => Plan::steps(Pending::of(
                About::Open {
                    opened: Opened::Shown { session },
                },
                show.map(|how| Step::Show(name, how)),
            )),
            TerminalState::Down => {
                let kept = self.kept_terminals.get(&session.id).unwrap_or(&name);
                let restarted = self.restarted(session);
                let name = restarted.terminal();
                let opened = Opened::Restarted {
                    session: restarted.clone(),
                };
                let start = Step::Start(StartTerminal {
                    name: name.clone(),
                    directory: restarted.path.clone(),
                    runs: Runs::shell(first),
                });
                let save = Step::Save(restarted);
                let (about, steps) = match *kept == name {
                    true => (About::Open { opened }, [start, save]),
                    false => (About::OpenUnderNewName { opened }, [save, start]),
                };
                let show = show.map(|how| Step::Show(name, how));
                Plan::steps(Pending::of(about, steps.into_iter().chain(show)))
            }
        }
    }

    fn open_terminal(&self, name: TerminalName, how: Show) -> Plan {
        let refused = |error| Plan::answer(Answer::TerminalOpened(Err(error)));
        match self.live.knows(&name) {
            Some(true) => Plan::steps(Pending::of(
                About::OpenTerminal { name: name.clone() },
                [Step::Show(name, how)],
            )),
            Some(false) => refused(OpenTerminalError::NotThere { name }),
            None => {
                let reason = self.not_listed().unwrap_or_default();
                refused(OpenTerminalError::TerminalsNotListed { name, reason })
            }
        }
    }

    fn open_shell(&self, directory: PathBuf, names: &[TerminalName], show: Option<Show>) -> Plan {
        let LiveTerminals::Listed(live) = &self.live else {
            let reason = self.not_listed().unwrap_or_default();
            return Plan::answer(Answer::ShellOpened(Err(
                OpenShellError::TerminalsNotListed { reason },
            )));
        };
        let (opened, start) = match self.shell_in(live, &directory) {
            Some((name, _)) => {
                let terminal = name.clone();
                (OpenedShell::Ran { terminal }, None)
            }
            None => {
                let terminal = self.free_terminal(live, names, &directory);
                let start = StartTerminal {
                    name: terminal.clone(),
                    directory,
                    runs: Runs::Shell,
                };
                (OpenedShell::Started { terminal }, Some(start))
            }
        };
        let name = opened.terminal().clone();
        let steps = start.map(Step::Start).into_iter();
        Plan::steps(Pending::of(
            About::OpenShell { opened },
            steps.chain(show.map(|how| Step::Show(name, how))),
        ))
    }

    fn end_shells(&self, directory: &Path) -> Plan {
        let LiveTerminals::Listed(live) = &self.live else {
            let reason = self.not_listed().unwrap_or_default();
            return Plan::answer(Answer::ShellsEnded(Err(
                EndShellsError::TerminalsNotListed { reason },
            )));
        };
        let shells = live
            .iter()
            .filter(|(name, terminal)| terminal.directory == directory && self.is_no_session(name))
            .filter(|(_, terminal)| terminal.started_by == StartedBy::Komrade);
        let steps = shells.map(|(name, _)| Step::End(name.clone()));
        Plan::steps(Pending::of(About::EndShells, steps))
    }

    /// The names that a new terminal cannot have: those of what is alive, and of the sessions whose terminal is down, but
    /// for `but`. Such a one would take the new terminal for its own, and end it with itself.
    fn taken_terminals(
        &self,
        live: &BTreeMap<TerminalName, LiveTerminal>,
        but: Option<&SessionId>,
    ) -> BTreeMap<TerminalName, ()> {
        let others = self.records.iter().filter(|it| Some(&it.id) != but);
        let of_sessions = others.map(Session::terminal);
        let kept = self.kept_terminals.iter();
        let kept = kept.filter(|(id, _)| Some(*id) != but);
        let kept = kept.map(|(_, name)| name.clone());
        let names = live.keys().cloned().chain(of_sessions).chain(kept);
        names.map(|name| (name, ())).collect()
    }

    /// The first of `names` that is not [taken](Self::taken_terminals).
    fn free_terminal(
        &self,
        live: &BTreeMap<TerminalName, LiveTerminal>,
        names: &[TerminalName],
        directory: &Path,
    ) -> TerminalName {
        let taken = self.taken_terminals(live, None);
        let is_free = |name: &&TerminalName| name.free_among(&taken) == **name;
        names.iter().find(is_free).cloned().unwrap_or_else(|| {
            let last = names.last().cloned();
            last.unwrap_or_else(|| TerminalName::for_directory(directory))
                .free_among(&taken)
        })
    }

    /// Whether the terminal `name` is one that I started by hand: no session's, and not the lobby.
    fn is_no_session(&self, name: &TerminalName) -> bool {
        *name != Lobby::name() && self.of_terminal(name).is_none()
    }

    /// `session` as it is once its terminal is started again. One with a place gets the terminal that follows from its
    /// place and its name there, `terminal` when it has none yet: a session whose worktree was adopted while it ran
    /// kept the name of its terminal until now.
    fn restarted(&self, session: Session) -> Session {
        let place = self.place_of(&session);
        if place == Place::Free {
            return Session {
                terminal: Some(session.terminal()),
                ..session
            };
        }
        let name = match self.own_name_of(&session) {
            Some(name) => name,
            None => self.free_name(&place, &default_name(), Some(&session.id)),
        };
        let terminal = match &self.live {
            LiveTerminals::Listed(live) => {
                let taken = self.taken_terminals(live, Some(&session.id));
                place.terminal_of(&name).free_among(&taken)
            }
            LiveTerminals::NotListed { .. } => place.terminal_of(&name),
        };
        Session {
            terminal: Some(terminal),
            place,
            name: Some(name),
            ..session
        }
    }

    /// Gives each session whose terminal is not there the one that says that it was renamed for it. A komrade that was
    /// killed right after a rename did not keep the new name. No session takes the terminal of another one.
    fn find_renamed(&mut self) {
        let LiveTerminals::Listed(live) = &self.live else {
            return;
        };
        let taken: BTreeSet<_> = self.records.iter().map(Session::terminal).collect();
        for session in &mut self.records {
            let is_its_own = |(name, terminal): &(&TerminalName, &LiveTerminal)| {
                terminal.renamed_for.as_ref() == Some(&session.id) && !taken.contains(*name)
            };
            if !live.contains_key(&session.terminal())
                && let Some((name, _)) = live.iter().find(is_its_own)
            {
                let kept = session.found_in(name.clone());
                self.kept_terminals
                    .entry(session.id.clone())
                    .or_insert(kept);
            }
        }
    }

    fn rename(&self, id: &SessionId, name: SessionName) -> Plan {
        let refused = |error| Plan::answer(Answer::Renamed(Err(error)));
        let Some(session) = self.record(id) else {
            return refused(RenameSessionError::UnknownSession { id: id.clone() });
        };
        let from = session.terminal();
        let is_live = match self.live.knows(&from) {
            Some(is_live) => is_live,
            None => {
                let reason = self.not_listed().unwrap_or_default();
                return refused(RenameSessionError::TerminalsNotListed { reason });
            }
        };
        let place = self.place_of(session);
        let to = place.terminal_of(&name);
        if self.is_taken(&place, &name, Some(id)) {
            return refused(RenameSessionError::NameTaken { name, terminal: to });
        }
        let renamed = Session {
            place,
            name: Some(name),
            terminal: Some(to.clone()),
            ..session.clone()
        };
        let mut steps = Vec::new();
        if is_live && from != to {
            steps.push(Step::Rename {
                of: id.clone(),
                from: from.clone(),
                to,
            });
        }
        steps.push(Step::Save(renamed.clone()));
        Plan::steps(Pending::of(
            About::Rename {
                session: renamed,
                from,
            },
            steps,
        ))
    }

    /// The terminals that are alive, by name, whether they are a session's or not. The lobby is one.
    ///
    /// `None` when the terminals could not be listed: that says nothing of what runs.
    pub fn alive(&self) -> Option<&BTreeMap<TerminalName, LiveTerminal>> {
        match &self.live {
            LiveTerminals::Listed(live) => Some(live),
            LiveTerminals::NotListed { .. } => None,
        }
    }

    /// Why the terminals could not be listed, when they could not.
    pub fn not_listed(&self) -> Option<String> {
        match &self.live {
            LiveTerminals::Listed(_) => None,
            LiveTerminals::NotListed { reason } => Some(reason.clone()),
        }
    }

    fn start(&self, start: StartSession, now: DateTime<Utc>) -> Plan {
        let LiveTerminals::Listed(live) = &self.live else {
            let reason = self.not_listed().unwrap_or_default();
            return Plan::answer(Answer::Started(Err(
                StartSessionError::TerminalsNotListed { reason },
            )));
        };
        let (place, own_name, name) = match start.called {
            Called::AfterDirectory => {
                let taken = self.taken_terminals(live, None);
                let name = TerminalName::for_directory(&start.directory).free_among(&taken);
                (Place::Free, None, name)
            }
            Called::In { place, name } => {
                let place = match place {
                    Place::Free => self.place_at(&start.directory),
                    place => place,
                };
                let name = self.free_name(&place, &name.unwrap_or_else(default_name), None);
                let terminal = place.terminal_of(&name);
                (place, Some(name), terminal)
            }
        };
        let session = Session {
            id: start.id,
            path: start.directory,
            branch: start.branch,
            prompt: start.prompt,
            created_at: now,
            source_path: start.source_path,
            source_branch: start.source_branch,
            terminal: Some(name.clone()),
            place,
            name: own_name,
            owner: start.owner,
            conversation: None,
            first_agent_at: None,
            main_since: None,
        };
        let mut steps = vec![
            Step::Save(session.clone()),
            Step::Start(StartTerminal {
                name: name.clone(),
                directory: session.path.clone(),
                runs: Runs::shell(start.first),
            }),
        ];
        if let Some(how) = start.show {
            steps.push(Step::Show(name, how));
        }
        let started = self.addressed(&session, &start.asked_by);
        Plan::steps(Pending::of(About::Start(started), steps))
    }

    fn addressed(&self, session: &Session, asked_by: &AskedBy) -> Addressed {
        Addressed {
            session: session.clone(),
            address: self.address_of(session),
            asked_by: asked_by.clone(),
        }
    }

    fn end(&self, id: &SessionId, caller: &Caller, asked_by: &AskedBy) -> Plan {
        let Some(session) = self.record(id) else {
            return Plan::answer(Answer::Ended(Err(EndSessionError::UnknownSession {
                id: id.clone(),
            })));
        };
        let name = session.terminal();
        let ending = self.addressed(session, asked_by);
        let mut steps = Vec::new();
        // The record outlives the terminal: nothing else says whose what runs there is when this is cut off.
        if self.live.may_have(&name) {
            steps.extend(self.lobby_for(session, caller));
            steps.push(Step::End(name));
        }
        steps.push(Step::Remove(ending.clone()));
        Plan::steps(Pending::of(About::End(ending), steps))
    }

    /// Sends the clients of the terminal of `leaving` to the lobby, when `caller` is in it.
    fn lobby_for(&self, leaving: &Session, caller: &Caller) -> Option<Step> {
        match caller {
            Caller::InSession {
                terminal,
                lobby,
                now,
            } if *terminal == leaving.terminal() => {
                Some(Step::EnterLobby(self.enter_lobby(leaving, lobby, *now)))
            }
            Caller::InSession { .. } | Caller::Elsewhere => None,
        }
    }

    fn enter_lobby(
        &self,
        leaving: &Session,
        lobby: &Lobby,
        now: DateTime<FixedOffset>,
    ) -> EnterLobby {
        let name = Lobby::name();
        let today = now.date_naive();
        let started_today = self
            .records
            .iter()
            .filter(|session| session.id != leaving.id)
            .filter(|session| session.created_at.with_timezone(now.offset()).date_naive() == today)
            .count();
        let from = leaving.terminal();
        EnterLobby {
            bulletin: Bulletin::of_removal(&from, now, started_today),
            start: (self.live.knows(&name) != Some(true)).then(|| StartTerminal {
                name: name.clone(),
                directory: lobby.cwd.clone(),
                runs: Runs::Command {
                    command: lobby.command.clone(),
                },
            }),
            from,
            lobby: name,
        }
    }

    fn forget(&self, ids: &[SessionId], asked_by: &AskedBy) -> Plan {
        let mut steps = Vec::new();
        for id in ids {
            let Some(session) = self.record(id) else {
                return Plan::answer(Answer::Forgotten(Err(
                    ForgetSessionsError::UnknownSession { id: id.clone() },
                )));
            };
            let name = session.terminal();
            if self.live.may_have(&name) {
                steps.push(Step::End(name));
            }
            steps.push(Step::Remove(self.addressed(session, asked_by)));
        }
        Plan::steps(Pending::of(
            About::Forget {
                forgotten: Vec::new(),
            },
            steps,
        ))
    }

    /// The sessions in one of `directories`, or below it, whose own is there, and that are not in `place`.
    fn others_inside(&self, directories: &[PathBuf], place: &Place) -> Vec<Session> {
        self.records
            .iter()
            .filter(|session| !self.has_no_directory(session))
            .filter(|session| {
                let own = self.directory_of(session);
                directories
                    .iter()
                    .any(|directory| own.starts_with(directory))
            })
            .filter(|session| self.place_of(session) != *place)
            .cloned()
            .collect()
    }

    fn end_all_of(
        &self,
        workspace: WorkspaceAddress,
        going: &[PathBuf],
        held_back: &BTreeSet<SessionId>,
        caller: &Caller,
        asked_by: &AskedBy,
    ) -> Plan {
        let place = Place::Workspace {
            workspace: workspace.clone(),
        };
        let sessions = self.others_inside(going, &place);
        if !sessions.is_empty() {
            return Plan::answer(Answer::EndedAll(Err(EndAllError::OthersInside {
                sessions,
            })));
        }
        if let Some(reason) = self.not_listed() {
            return Plan::answer(Answer::EndedAll(Err(EndAllError::TerminalsNotListed {
                reason,
            })));
        }
        let own = self.part_of(&workspace);
        let holding = own
            .clone()
            .filter(|session| held_back.contains(&session.id));
        let sessions: Vec<_> = holding.cloned().collect();
        if !sessions.is_empty() {
            return Plan::answer(Answer::EndedAll(Err(EndAllError::HeldBack { sessions })));
        }
        // Whoever asks may run in its terminal, and hears what keeps another session from ending only while it is there.
        let (of_caller, others): (Vec<_>, Vec<_>) =
            own.partition(|session| self.lobby_for(session, caller).is_some());
        let mut steps = Vec::new();
        for session in others.into_iter().chain(of_caller) {
            // A record outlives its terminal when this is cut off, so the next try still finds the session.
            let name = session.terminal();
            if self.live.may_have(&name) {
                steps.extend(self.lobby_for(session, caller));
                steps.push(Step::End(name));
            }
            steps.push(Step::Remove(self.addressed(session, asked_by)));
        }
        Plan::steps(Pending::of(About::EndAll { ended: Vec::new() }, steps))
    }

    fn keep_places(&self) -> Plan {
        let (there, coming): (Vec<_>, Vec<_>) = self
            .records
            .iter()
            .map(|session| (session, self.place_of(session)))
            .partition(|(session, place)| session.place == *place);
        let mut names: BTreeSet<(Place, String)> = there
            .into_iter()
            .map(|(session, place)| (place, self.name_of(session)))
            .collect();
        let mut moved = Vec::new();
        let mut steps = Vec::new();
        for (session, place) in coming {
            let is_anothers =
                |name: &SessionName| names.contains(&(place.clone(), name.as_str().to_owned()));
            let renamed = session.name.as_ref().filter(|name| is_anothers(name));
            let renamed = renamed.map(|name| {
                (2_u32..)
                    .map(|number| numbered(name, number))
                    .find(|name| {
                        !is_anothers(name) && !self.is_taken(&place, name, Some(&session.id))
                    })
                    .expect("finitely many sessions leave a number free")
            });
            let session = Session {
                place: place.clone(),
                name: renamed.clone().or_else(|| session.name.clone()),
                ..session.clone()
            };
            names.insert((place, self.name_of(&session)));
            moved.push(session.id.clone());
            steps.push(Step::SavePlace { session, renamed });
        }
        let about = About::KeepPlaces {
            moved,
            not_kept: Vec::new(),
        };
        Plan::steps(Pending::of(about, steps))
    }

    fn orphan(&self, id: &SessionId) -> Plan {
        let Some(session) = self.record(id) else {
            return Plan::answer(Answer::Orphaned(Err(OrphanSessionError::UnknownSession {
                id: id.clone(),
            })));
        };
        let orphaned = Session {
            owner: None,
            ..session.clone()
        };
        Plan::steps(Pending::of(
            About::Orphan {
                session: orphaned.clone(),
            },
            [Step::Save(orphaned)],
        ))
    }

    fn set_main(&self, id: SessionId, now: DateTime<Utc>) -> Plan {
        let named = |result| Plan::answer(Answer::MainNamed(result));
        let Some(session) = self.record(&id) else {
            return named(Err(SetMainSessionError::UnknownSession { id }));
        };
        let Some(address) = self.address_of(session) else {
            return named(Err(SetMainSessionError::InNoWorkspace { id }));
        };
        // Also when it is the last one named already: one that was named after it may be a record that cannot be read now.
        let session = Session {
            main_since: Some(self.next_moment_there(session, |it| it.main_since, now)),
            ..session.clone()
        };
        let step = Step::Save(session.clone());
        Plan::steps(Pending::of(About::SetMain { session, address }, [step]))
    }

    /// `now`, or right after the latest `moment` of the sessions where `session` is, when the clock was set back since.
    fn next_moment_there(
        &self,
        session: &Session,
        moment: impl Fn(&Session) -> Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> DateTime<Utc> {
        let place = self.place_of(session);
        let there = self.records.iter().filter(|it| self.place_of(it) == place);
        let latest = there.filter_map(moment).max();
        latest.map_or(now, |latest| now.max(latest + TimeDelta::microseconds(1)))
    }

    fn keep_conversation(
        &self,
        id: SessionId,
        conversation: Conversation,
        now: DateTime<Utc>,
    ) -> Plan {
        let kept = |result| Plan::answer(Answer::ConversationKept(result));
        match self.record(&id) {
            None => kept(Err(KeepConversationError::UnknownSession { id })),
            Some(session) if session.conversation.as_ref() == Some(&conversation) => kept(Ok(())),
            Some(session) => {
                let first_agent_at = session.had_an_agent_since().unwrap_or_else(|| {
                    self.next_moment_there(session, Session::had_an_agent_since, now)
                });
                let session = Session {
                    first_agent_at: Some(first_agent_at),
                    conversation: Some(conversation),
                    ..session.clone()
                };
                Plan::steps(Pending::of(
                    About::KeepConversation { id },
                    [Step::Save(session)],
                ))
            }
        }
    }

    fn record(&self, id: &SessionId) -> Option<&Session> {
        self.records.iter().find(|session| &session.id == id)
    }

    /// Hands out the next step of the request of `ticket`, or its answer when no step is left.
    fn advance(&mut self, ticket: Ticket) -> Vec<Output> {
        let mut outputs = Vec::new();
        let Some(pending) = self.pending.get_mut(&ticket) else {
            return vec![Output::Unexpected { ticket }];
        };
        loop {
            match pending.steps.pop_front() {
                Some(Step::EnterLobby(enter)) => outputs.push(Output::EnterLobby(enter)),
                Some(step) => {
                    outputs.push(step.output(ticket));
                    pending.current = Some(step);
                    return outputs;
                }
                None => break,
            }
        }
        let pending = self
            .pending
            .remove(&ticket)
            .expect("the request is pending");
        outputs.extend(pending.about.succeeded(ticket));
        outputs
    }

    /// How the current step of the request of `ticket` went.
    fn carried(&mut self, ticket: Ticket, done: Done, result: Result<(), String>) -> Vec<Output> {
        let result = result.map_err(NotCarried::failed);
        self.went(ticket, done, result)
    }

    /// The same, of a step of which that may not be known.
    fn went(&mut self, ticket: Ticket, done: Done, result: Result<(), NotCarried>) -> Vec<Output> {
        let Some(pending) = self.pending.get_mut(&ticket) else {
            return vec![Output::Unexpected { ticket }];
        };
        let Some(step) = pending.current.take_if(|step| step.is(done)) else {
            return vec![Output::Unexpected { ticket }];
        };
        match result {
            Ok(()) => {
                self.apply(&step);
                if let (
                    Step::Remove(removed),
                    Some(Pending {
                        about: About::Forget { forgotten: gone } | About::EndAll { ended: gone },
                        ..
                    }),
                ) = (&step, self.pending.get_mut(&ticket))
                {
                    gone.push(removed.clone());
                }
                self.advance(ticket)
            }
            Err(why) if let Step::SavePlace { session, .. } = &step => {
                if let About::KeepPlaces { not_kept, .. } = &mut pending.about {
                    let session = session.clone();
                    let reason = why.reason;
                    not_kept.push(PlaceNotKept { session, reason });
                }
                self.advance(ticket)
            }
            Err(why) => match pending.undo(&step, why) {
                Undo::Steps => self.advance(ticket),
                Undo::Nothing { why } => {
                    let pending = self
                        .pending
                        .remove(&ticket)
                        .expect("the request is pending");
                    pending.about.failed(ticket, &step, why)
                }
            },
        }
    }

    fn replace(&mut self, session: &Session) {
        self.records.retain(|kept| kept.id != session.id);
        self.records.push(session.clone());
        self.records
            .sort_by_key(|session| std::cmp::Reverse(session.created_at));
    }

    /// What a step that went well changes in what the sessions hold.
    fn apply(&mut self, step: &Step) {
        match step {
            Step::Save(session) => {
                self.kept_terminals.remove(&session.id);
                self.replace(session);
            }
            // The store has its terminal as before.
            Step::SavePlace { session, .. } => self.replace(session),
            Step::Remove(it) => {
                self.kept_terminals.remove(&it.session.id);
                self.records.retain(|kept| kept.id != it.session.id);
            }
            Step::Start(start) => {
                if let LiveTerminals::Listed(live) = &mut self.live {
                    live.insert(
                        start.name.clone(),
                        LiveTerminal::started_in(&start.directory),
                    );
                }
            }
            Step::Rename { from, to, of: _ } => {
                if let LiveTerminals::Listed(live) = &mut self.live
                    && let Some(terminal) = live.remove(from)
                {
                    live.insert(to.clone(), terminal);
                }
            }
            Step::End(name) => {
                if let LiveTerminals::Listed(live) = &mut self.live {
                    live.remove(name);
                }
            }
            Step::Show(..) | Step::EnterLobby(_) => {}
        }
    }
}

/// The name of a session that is started with none.
fn default_name() -> SessionName {
    SessionName::new("terminal").expect("`terminal` is a name")
}

/// `name` itself for 1, and `<name>-2` for 2, cut short when it would be longer than a name may be.
fn numbered(name: &SessionName, number: u32) -> SessionName {
    if number == 1 {
        return name.clone();
    }
    let suffix = format!("-{number}");
    // A name is ASCII, so any cut is one between characters.
    let kept = name.as_str().len().min(SessionName::LONGEST - suffix.len());
    SessionName::new(&format!("{}{suffix}", &name.as_str()[..kept]))
        .expect("the start of a name and a number are a name")
}

/// What is left to do for a request whose step failed.
enum Undo {
    /// The steps that take back what was done, which are its steps now.
    Steps,
    /// Nothing, and `why` it failed.
    Nothing { why: NotCarried },
}

/// Why a step is not known to be done.
struct NotCarried {
    how: HowFar,
    reason: String,
}

/// Whether a step that is not known to be done may be done all the same.
enum HowFar {
    /// It is not done.
    Failed,
    /// It may be done. Only the start and the renaming of a terminal say so.
    Unclear,
}

impl NotCarried {
    fn failed(reason: String) -> Self {
        Self {
            how: HowFar::Failed,
            reason,
        }
    }
}

/// Which input came back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Done {
    Saved,
    Removed,
    Started,
    Shown,
    Renamed,
    Ended,
}

impl Pending {
    fn of(about: About, steps: impl IntoIterator<Item = Step>) -> Self {
        Self {
            about,
            current: None,
            steps: steps.into_iter().collect(),
        }
    }

    /// Takes back what was done before `step` failed, when that leaves a terminal without its record:
    /// a rename leaves one with a name that no record has.
    fn undo(&mut self, step: &Step, why: NotCarried) -> Undo {
        match (&self.about, step) {
            (About::Rename { session, from }, Step::Save(_)) if session.terminal() != *from => {
                self.steps = VecDeque::from([Step::Rename {
                    of: session.id.clone(),
                    from: session.terminal(),
                    to: from.clone(),
                }]);
                self.about = About::RenameUndone {
                    id: session.id.clone(),
                    reason: why.reason,
                };
                Undo::Steps
            }
            _ => Undo::Nothing { why },
        }
    }
}

impl Step {
    fn output(&self, ticket: Ticket) -> Output {
        match self {
            Step::Save(session) => Output::Save {
                ticket,
                session: session.clone(),
            },
            Step::SavePlace { session, renamed } => Output::SavePlace {
                ticket,
                id: session.id.clone(),
                place: session.place.clone(),
                renamed: renamed.clone(),
            },
            Step::Remove(removed) => Output::Remove {
                ticket,
                id: removed.session.id.clone(),
            },
            Step::Start(start) => Output::Start {
                ticket,
                start: start.clone(),
            },
            Step::Show(name, how) => Output::Show {
                ticket,
                name: name.clone(),
                how: how.clone(),
            },
            Step::Rename { of, from, to } => Output::Rename {
                ticket,
                of: of.clone(),
                from: from.clone(),
                to: to.clone(),
            },
            Step::End(name) => Output::End {
                ticket,
                name: name.clone(),
            },
            Step::EnterLobby(enter) => Output::EnterLobby(enter.clone()),
        }
    }

    fn is(&self, done: Done) -> bool {
        matches!(
            (self, done),
            (Step::Save(_) | Step::SavePlace { .. }, Done::Saved)
                | (Step::Remove(_), Done::Removed)
                | (Step::Start(_), Done::Started)
                | (Step::Show(..), Done::Shown)
                | (Step::Rename { .. }, Done::Renamed)
                | (Step::End(_), Done::Ended)
        )
    }
}

impl About {
    fn succeeded(self, ticket: Ticket) -> Vec<Output> {
        let answer = |answer| Output::Answer { ticket, answer };
        match self {
            About::Open { opened } | About::OpenUnderNewName { opened } => {
                vec![answer(Answer::Opened(Ok(opened)))]
            }
            About::OpenTerminal { .. } => vec![answer(Answer::TerminalOpened(Ok(())))],
            About::OpenShell { opened } => vec![answer(Answer::ShellOpened(Ok(opened)))],
            About::EndShells => vec![answer(Answer::ShellsEnded(Ok(())))],
            About::Start(Addressed {
                session,
                address,
                asked_by,
            }) => vec![
                Output::Event(SessionsEvent::SessionStarted {
                    session: session.clone(),
                    address,
                    asked_by,
                }),
                answer(Answer::Started(Ok(session))),
            ],
            About::Rename { session, .. } => vec![answer(Answer::Renamed(Ok(session)))],
            About::RenameUndone { id, reason } => {
                vec![answer(Answer::Renamed(Err(RenameSessionError::NotSaved {
                    id,
                    reason,
                })))]
            }
            About::End(ended) => vec![ended.ended(), answer(Answer::Ended(Ok(ended.session)))],
            About::Forget { forgotten } => {
                let mut outputs = ended(&forgotten);
                let forgotten = forgotten.into_iter().map(|it| it.session).collect();
                outputs.push(answer(Answer::Forgotten(Ok(forgotten))));
                outputs
            }
            About::EndAll { ended: gone } => {
                let mut outputs = ended(&gone);
                let gone = gone.into_iter().map(|it| it.session).collect();
                outputs.push(answer(Answer::EndedAll(Ok(gone))));
                outputs
            }
            About::KeepPlaces { moved, not_kept } => {
                let kept = match not_kept.is_empty() {
                    true => Ok(()),
                    false => Err(KeepPlacesError::NotSaved { sessions: not_kept }),
                };
                let mut outputs = Vec::new();
                if !moved.is_empty() {
                    let placed = SessionsEvent::SessionsPlaced { ids: moved };
                    outputs.push(Output::Event(placed));
                }
                outputs.push(answer(Answer::PlacesKept(kept)));
                outputs
            }
            About::Orphan { session } => vec![answer(Answer::Orphaned(Ok(session)))],
            About::SetMain { session, address } => vec![
                Output::Event(SessionsEvent::MainSessionNamed {
                    session: session.clone(),
                    address,
                }),
                answer(Answer::MainNamed(Ok(session))),
            ],
            About::KeepConversation { id } => vec![
                Output::Event(SessionsEvent::ConversationKept { id }),
                answer(Answer::ConversationKept(Ok(()))),
            ],
        }
    }

    /// What is said when `step` failed: the answer, after the sessions that ended before it.
    fn failed(self, ticket: Ticket, step: &Step, why: NotCarried) -> Vec<Output> {
        let answer = |answer| Output::Answer { ticket, answer };
        let NotCarried { how, reason } = why;
        match (self, step) {
            (About::Open { .. } | About::OpenUnderNewName { .. }, Step::Show(name, how)) => {
                vec![answer(Answer::Opened(Err(OpenSessionError::NotShown {
                    name: name.clone(),
                    how: how.clone(),
                    reason,
                })))]
            }
            (About::OpenTerminal { name }, _) => {
                vec![answer(Answer::TerminalOpened(Err(
                    OpenTerminalError::NotShown { name, reason },
                )))]
            }
            (About::OpenShell { opened }, step) => {
                let name = opened.terminal().clone();
                let error = match (step, how) {
                    (Step::Show(..), _) => OpenShellError::NotShown { name, reason },
                    (_, HowFar::Failed) => OpenShellError::NotStarted { name, reason },
                    (_, HowFar::Unclear) => OpenShellError::StartUnclear { name, reason },
                };
                vec![answer(Answer::ShellOpened(Err(error)))]
            }
            (About::EndShells, step) => {
                let Step::End(name) = step else {
                    unreachable!("shells only end");
                };
                let name = name.clone();
                vec![answer(Answer::ShellsEnded(Err(EndShellsError::NotEnded {
                    name,
                    reason,
                })))]
            }
            (About::Open { opened }, Step::Save(_)) => {
                vec![answer(Answer::Opened(Err(
                    OpenSessionError::RestartedNotKept {
                        name: opened.session().terminal(),
                        reason,
                        session: Box::new(opened.session().clone()),
                    },
                )))]
            }
            (About::OpenUnderNewName { opened }, Step::Save(_)) => {
                let error = OpenSessionError::NotRestarted {
                    name: opened.session().terminal(),
                    reason: format!("its new name could not be kept: {reason}"),
                };
                vec![answer(Answer::Opened(Err(error)))]
            }
            (About::Open { opened } | About::OpenUnderNewName { opened }, _) => {
                let name = opened.session().terminal();
                let error = match how {
                    HowFar::Failed => OpenSessionError::NotRestarted { name, reason },
                    HowFar::Unclear => OpenSessionError::StartUnclear { name, reason },
                };
                vec![answer(Answer::Opened(Err(error)))]
            }
            (About::Start(_), Step::Save(_)) => {
                vec![answer(Answer::Started(Err(StartSessionError::NotSaved {
                    reason,
                })))]
            }
            (About::Start(_), Step::Show(name, _)) => {
                vec![answer(Answer::Started(Err(StartSessionError::NotShown {
                    name: name.clone(),
                    reason,
                })))]
            }
            (About::Start(Addressed { session, .. }), _) => {
                let name = session.terminal();
                let error = match how {
                    HowFar::Failed => StartSessionError::NotStarted { name, reason },
                    HowFar::Unclear => StartSessionError::StartUnclear { name, reason },
                };
                vec![answer(Answer::Started(Err(error)))]
            }
            (About::Rename { session, .. }, Step::Save(_)) => {
                vec![answer(Answer::Renamed(Err(RenameSessionError::NotSaved {
                    id: session.id,
                    reason,
                })))]
            }
            (About::Rename { from, .. }, _) => {
                let terminal = from;
                let error = match how {
                    HowFar::Failed => RenameSessionError::TerminalNotRenamed { terminal, reason },
                    HowFar::Unclear => RenameSessionError::RenameUnclear { terminal, reason },
                };
                vec![answer(Answer::Renamed(Err(error)))]
            }
            // Its terminal keeps the new name, which the record does not have: it is listed as one started by hand.
            (About::RenameUndone { id, reason }, _) => {
                vec![answer(Answer::Renamed(Err(RenameSessionError::NotSaved {
                    id,
                    reason,
                })))]
            }
            (About::End(_), Step::End(name)) => {
                vec![answer(Answer::Ended(Err(EndSessionError::TerminalLeft {
                    name: name.clone(),
                    reason,
                })))]
            }
            (About::End(Addressed { session, .. }), _) => {
                vec![answer(Answer::Ended(Err(EndSessionError::NotForgotten {
                    id: session.id,
                    reason,
                })))]
            }
            (About::Forget { forgotten: gone }, step) => {
                let forgotten = gone.iter().map(|it| it.session.id.clone()).collect();
                let error = match step {
                    Step::End(name) => ForgetSessionsError::TerminalLeft {
                        name: name.clone(),
                        forgotten,
                        reason,
                    },
                    step => ForgetSessionsError::NotForgotten {
                        id: step
                            .session_id()
                            .expect("a session is forgotten in two steps"),
                        forgotten,
                        reason,
                    },
                };
                let mut outputs = ended(&gone);
                outputs.push(answer(Answer::Forgotten(Err(error))));
                outputs
            }
            (About::EndAll { ended: gone }, step) => {
                let error = match step {
                    Step::End(name) => EndAllError::TerminalLeft {
                        name: name.clone(),
                        reason,
                    },
                    step => EndAllError::NotForgotten {
                        id: step
                            .session_id()
                            .expect("a session of a workspace ends in two steps"),
                        reason,
                    },
                };
                let mut outputs = ended(&gone);
                outputs.push(answer(Answer::EndedAll(Err(error))));
                outputs
            }
            (about @ About::KeepPlaces { .. }, _) => about.succeeded(ticket),
            (About::SetMain { session, .. }, _) => {
                let error = SetMainSessionError::NotSaved {
                    id: session.id,
                    reason,
                };
                vec![answer(Answer::MainNamed(Err(error)))]
            }
            (About::KeepConversation { id }, _) => {
                let error = KeepConversationError::NotSaved { id, reason };
                vec![answer(Answer::ConversationKept(Err(error)))]
            }
            (About::Orphan { session }, _) => {
                vec![answer(Answer::Orphaned(Err(
                    OrphanSessionError::NotSaved {
                        id: session.id,
                        reason,
                    },
                )))]
            }
        }
    }
}

/// That each of `sessions` ended.
fn ended(sessions: &[Addressed]) -> Vec<Output> {
    sessions.iter().map(Addressed::ended).collect()
}

impl Addressed {
    fn ended(&self) -> Output {
        Output::Event(SessionsEvent::SessionEnded {
            session: self.session.clone(),
            address: self.address.clone(),
            asked_by: self.asked_by.clone(),
        })
    }
}

impl Step {
    fn session_id(&self) -> Option<SessionId> {
        match self {
            Step::Save(session)
            | Step::SavePlace { session, .. }
            | Step::Remove(Addressed { session, .. }) => Some(session.id.clone()),
            _ => None,
        }
    }
}
