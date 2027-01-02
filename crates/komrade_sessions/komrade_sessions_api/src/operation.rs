//! The operations of the sessions, each with its answer and its error.

use std::path::PathBuf;

use komrade_control_api::{AnyOperation, Operation};
use komrade_kernel::{SessionId, SessionName, WorkspaceAddress};
use serde::{Deserialize, Serialize};

use crate::Sessions;
use crate::agent::ReportAgent;
use crate::agent_start::{StartSessionWithAgent, TakeAgentStart};
use crate::command_line::CommandLine;
use crate::list::{Place, Session};
use crate::made_worktree::{EndSessionWithWorktree, StartSessionInWorktree, WorkToLose};
use crate::names::{ClientName, TerminalName};
use crate::token::{TakeSessionToken, WhoAmI};

/// Every operation of the sessions, as the server reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum SessionsOperation {
    StartSession(StartSession),
    StartSessionInWorktree(StartSessionInWorktree),
    StartSessionWithAgent(StartSessionWithAgent),
    RenameSession(RenameSession),
    SetMainSession(SetMainSession),
    EndSession(EndSession),
    EndSessionWithWorktree(EndSessionWithWorktree),
    PruneSessions(PruneSessions),
    StartTerminal(StartTerminal),
    StartShell(StartShell),
    OpenTerminal(OpenTerminal),
    ReadTerminal(ReadTerminal),
    WhatRuns(WhatRuns),
    ReportAgent(ReportAgent),
    TakeAgentStart(TakeAgentStart),
    TakeSessionToken(TakeSessionToken),
    WhoAmI(WhoAmI),
}

impl AnyOperation for SessionsOperation {
    const NAMES: &'static [&'static str] = &[
        StartSession::NAME,
        StartSessionInWorktree::NAME,
        StartSessionWithAgent::NAME,
        RenameSession::NAME,
        SetMainSession::NAME,
        EndSession::NAME,
        EndSessionWithWorktree::NAME,
        PruneSessions::NAME,
        StartTerminal::NAME,
        StartShell::NAME,
        OpenTerminal::NAME,
        ReadTerminal::NAME,
        WhatRuns::NAME,
        ReportAgent::NAME,
        TakeAgentStart::NAME,
        TakeSessionToken::NAME,
        WhoAmI::NAME,
    ];
}

/// `start-session`: start a session in a directory that is there, with my shell in it. Answered with the session.
///
/// `{ "operation": "start-session", "directory": "/home/tom/notes", "name": "notes" }`
///
/// It makes no worktree, and nothing shows it: [`OpenTerminal`] does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartSession {
    /// An absolute path on the machine of the daemon.
    pub directory: PathBuf,
    /// Where it lives. When it is not there, or `free`, its place is whose the directory is: a workspace, a Komrade,
    /// or nobody. So no session is free in the directory of a workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    /// What to call it, `terminal` when it is not there. It gets a number when it is taken in its place: `claude-2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<SessionName>,
    /// What it is started for, in my words. It is kept with the session, and nothing runs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// What my shell runs first, with its configuration. The shell stays when it ends. It is not kept: a session that
    /// is down starts again with my shell alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<CommandLine>,
}

impl Operation for StartSession {
    type Feature = Sessions;
    const NAME: &'static str = "start-session";
    type Answer = Session;
    type Error = StartSessionError;
}

/// `rename-session`: give the session `id` another name in its place. Its tmux session gets the name that follows,
/// also while it runs. Answered with the session as it is now.
///
/// `{ "operation": "rename-session", "id": "a1b2c3d4", "name": "login" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameSession {
    pub id: SessionId,
    pub name: SessionName,
}

impl Operation for RenameSession {
    type Feature = Sessions;
    const NAME: &'static str = "rename-session";
    type Answer = Session;
    type Error = RenameSessionError;
}

/// `set-main-session`: name the session `id` the main one of its workspace, which gets the mail to that. It is refused to
/// a session. Answered with the session as it is now.
///
/// `{ "operation": "set-main-session", "id": "a1b2c3d4" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetMainSession {
    pub id: SessionId,
}

impl Operation for SetMainSession {
    type Feature = Sessions;
    const NAME: &'static str = "set-main-session";
    type Answer = Session;
    type Error = SetMainSessionError;
}

/// `end-session`: end the session `id`, with what runs in it. Its directory stays.
/// Answered with the session as it was.
///
/// `{ "operation": "end-session", "id": "a1b2c3d4" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndSession {
    pub id: SessionId,
    /// Who asks, when they are in a tmux session. When it is the one that ends, its clients go to the lobby first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller: Option<Caller>,
}

/// Whoever ends a session from inside a tmux session, which they know and the daemon does not.
///
/// `{ "terminal": "komrade/fix-inbox/claude", "lobby": { "command": "komrade session pick", "directory": "/home/tom" } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caller {
    /// The tmux session they are in.
    pub terminal: TerminalName,
    pub lobby: Lobby,
}

/// How the lobby is started when it does not run: the tmux session that my client goes to when the one it shows ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lobby {
    /// What runs in it, as a line for the shell.
    pub command: String,
    pub directory: PathBuf,
}

impl Operation for EndSession {
    type Feature = Sessions;
    const NAME: &'static str = "end-session";
    type Answer = Session;
    type Error = EndSessionError;
}

/// `prune-sessions`: forget those of the sessions `ids` whose directory is gone, and end the tmux session of each that
/// still runs.
///
/// `{ "operation": "prune-sessions", "ids": ["a1b2c3d4"] }`
///
/// The live state says beforehand which are gone, by their state, `gone`. One that is not gone any more, or that ended
/// already, is left out, and one that became gone since is not pruned: nobody saw that one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PruneSessions {
    pub ids: Vec<SessionId>,
}

impl Operation for PruneSessions {
    type Feature = Sessions;
    const NAME: &'static str = "prune-sessions";
    type Answer = Pruned;
    type Error = PruneSessionsError;
}

/// The sessions that were pruned, each as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pruned {
    pub sessions: Vec<Session>,
}

/// `start-terminal`: start the tmux session of the session `id` again when it is gone, and show it to nobody.
///
/// `{ "operation": "start-terminal", "id": "a1b2c3d4" }`
///
/// For whoever attaches to it from a terminal that shows no tmux, which the daemon cannot do for them. The session
/// in the answer says what tmux calls it now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartTerminal {
    pub id: SessionId,
}

impl Operation for StartTerminal {
    type Feature = Sessions;
    const NAME: &'static str = "start-terminal";
    type Answer = StartedTerminal;
    type Error = StartTerminalError;
}

/// A session whose tmux session runs: `{ "outcome": "started", "session": { … } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartedTerminal {
    pub outcome: TerminalOutcome,
    pub session: Session,
}

/// What starting a tmux session came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalOutcome {
    /// It ran already.
    Ran,
    /// It was gone, and was started again in its directory.
    Started,
}

/// `start-shell`: start a tmux session with my shell in a directory, with no session of komrade, when none is there,
/// and show it to nobody.
///
/// `{ "operation": "start-shell", "directory": "/git/komrade/main" }`
///
/// Of several that are there it answers one that komrade started for the directory before one started there by hand,
/// and of those the one that was active last. A session that lives in the directory is none
/// of them. For whoever attaches to it from a terminal that shows no tmux: [`OpenTerminal`] shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartShell {
    /// An absolute path on the machine of the daemon.
    pub directory: PathBuf,
}

impl Operation for StartShell {
    type Feature = Sessions;
    const NAME: &'static str = "start-shell";
    type Answer = StartedShell;
    type Error = StartShellError;
}

/// A shell that runs: `{ "outcome": "started", "terminal": "main" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartedShell {
    pub outcome: TerminalOutcome,
    /// What tmux calls it.
    pub terminal: String,
}

/// `open-terminal`: show a tmux session in the tmux client `client`: that of a session, one I started
/// by hand, or my shell in a directory.
///
/// `{ "operation": "open-terminal", "of": { "kind": "terminal", "name": "notes" }, "client": "/dev/ttys004" }`
///
/// With no client it is shown in the one that I used last, which comes to the front. The tmux session of a session is
/// started again first when it is gone, and so is a shell when none is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenTerminal {
    pub of: TerminalOf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<ClientName>,
}

impl Operation for OpenTerminal {
    type Feature = Sessions;
    const NAME: &'static str = "open-terminal";
    type Answer = Opened;
    type Error = OpenTerminalError;
}

/// Which tmux session is meant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum TerminalOf {
    /// That of a session: `{ "kind": "session", "id": "a1b2c3d4" }`.
    Session { id: SessionId },
    /// The one that tmux calls `name`, whoever started it: `{ "kind": "terminal", "name": "notes" }`.
    Terminal { name: TerminalName },
    /// My shell in `directory`, as [`StartShell`] finds or starts it: `{ "kind": "shell", "directory": "/git/komrade/main" }`.
    Shell { directory: PathBuf },
}

/// `read-terminal`: what is on the screen of the tmux session `terminal` now, whoever started it.
///
/// `{ "operation": "read-terminal", "terminal": "notes" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadTerminal {
    pub terminal: TerminalName,
}

impl Operation for ReadTerminal {
    type Feature = Sessions;
    const NAME: &'static str = "read-terminal";
    type Answer = Screen;
    type Error = ReadTerminalError;
}

/// `what-runs`: whether anything would be lost if the session `id` ended now. Whoever wants to end it asks this first.
///
/// `{ "operation": "what-runs", "id": "a1b2c3d4" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhatRuns {
    pub id: SessionId,
}

impl Operation for WhatRuns {
    type Feature = Sessions;
    const NAME: &'static str = "what-runs";
    type Answer = Running;
    type Error = WhatRunsError;
}

/// What runs in all the windows of a session.
///
/// With `serde`: `{ "running": "a-program" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "running", rename_all = "kebab-case")]
pub enum Running {
    /// No more than shells that wait for a line, or its tmux session does not run.
    Nothing,
    /// A program, also one that is stopped or in the background.
    AProgram,
}

/// What the active pane of a tmux session shows, as plain text, line by line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub text: String,
}

/// What opening a tmux session did: `"shown"` or `"started"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Opened {
    /// Its tmux session was there, and the terminal shows it.
    Shown,
    /// The tmux session of the session was gone, or there was no shell: it was started in the directory, and the terminal
    /// shows it.
    Started,
}

/// Why a session was not started.
///
/// With `serde`: `{ "error": "directory-unusable", "directory": "/gone", "reason": "it is not there" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum StartSessionError {
    /// The directory is no absolute path, or no directory is there.
    #[error("no session starts in `{directory}`: {reason}", directory = directory.display())]
    DirectoryUnusable { directory: PathBuf, reason: String },
    /// No session started.
    #[error("the worktree was not made: {reason}")]
    WorktreeNotMade { reason: String },
    /// Its tmux session could not be started, or the session could not be kept.
    #[error("the session did not start: {reason}")]
    NotStarted { reason: String },
    /// tmux did not say in time whether it started its tmux session. The session is kept, and is on the list. When it
    /// started, the command that I asked for runs in it, and the agent does not: what that starts with is gone.
    #[error("whether the session started is not known: {reason}")]
    NotKnown { reason: String },
    /// The session `id` is there with my shell in it, and its agent did not start there.
    #[error("the session runs, and its agent did not start: {reason}")]
    AgentNotStarted { id: SessionId, reason: String },
}

/// Why a session was not renamed.
///
/// With `serde`: `{ "error": "name-taken", "name": "login" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum RenameSessionError {
    /// No session of this machine has that ID.
    #[error("no session has that ID")]
    UnknownSession,
    /// Another session has that name in its place, or a tmux session has the name that follows from it.
    #[error("the name `{name}` is taken")]
    NameTaken { name: SessionName },
    /// tmux did not rename its tmux session, or the session could not be kept. It has the name it had.
    #[error("the session was not renamed: {reason}")]
    NotRenamed { reason: String },
    /// tmux did not say whether it renamed its tmux session. The session has the name it had, and renaming it again is
    /// safe: that finds its tmux session under either name.
    #[error("whether the session was renamed is not known: {reason}")]
    NotKnown { reason: String },
}

/// Why a session was not named the main one of its workspace.
///
/// With `serde`: `{ "error": "in-no-workspace" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum SetMainSessionError {
    #[error("the user alone names the main session of a workspace")]
    NotYours,
    /// No session of this machine has that ID.
    #[error("no session has that ID")]
    UnknownSession,
    #[error("the session is in no workspace")]
    InNoWorkspace,
    /// The main session is the one that it was.
    #[error("the session was not named the main one: {reason}")]
    NotSaved { reason: String },
}

/// Why a session did not end.
///
/// With `serde`: `{ "error": "unknown-session" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum EndSessionError {
    /// No session of this machine has that ID.
    #[error("no session has that ID")]
    UnknownSession,
    /// The session could not be forgotten. It stays, so it can be ended again, and its tmux session may have ended.
    #[error("the session did not end: {reason}")]
    NotEnded { reason: String },
    /// Its tmux session did not end. The session stays, so it can be ended again.
    #[error("the tmux session `{terminal}` did not end, so the session stays: {reason}")]
    TerminalLeft { terminal: String, reason: String },
    /// Its worktree holds what I did not agree to lose. Nothing went, and nothing ended.
    #[error("work would be lost with `{}`", directory.display())]
    WorkWouldBeLost {
        directory: PathBuf,
        /// All of it, to be agreed to as it is.
        lose: Box<WorkToLose>,
    },
    /// Its worktree goes with the workspace alone. Nothing ended.
    #[error("its worktree is the workspace `{workspace}`, and goes with that")]
    InWorkspace { workspace: WorkspaceAddress },
    /// Other sessions live in its worktree, by their tmux sessions. Nothing ended.
    #[error("other sessions live in its worktree: {}; end them first", terminals.join(", "))]
    HoldsSessions { terminals: Vec<String> },
    /// Its worktree was not removed, whatever I agree to. The session goes on.
    #[error("the worktree `{}` was not removed: {reason}", directory.display())]
    WorktreeStays { directory: PathBuf, reason: String },
}

/// Why not every session that was named and whose directory is gone was pruned.
///
/// With `serde`: `{ "error": "not-pruned", "pruned": ["a1b2c3d4"], "reason": "the disk is full" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum PruneSessionsError {
    /// Those of `pruned` went before one could not be forgotten, or its tmux session did not end. That one stays.
    #[error("not every session was pruned, {} were: {reason}", pruned.len())]
    NotPruned {
        pruned: Vec<SessionId>,
        reason: String,
    },
}

/// Why the tmux session of a session was not started.
///
/// With `serde`: `{ "error": "not-started", "reason": "no server" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum StartTerminalError {
    /// No session of this machine has that ID.
    #[error("no session has that ID")]
    UnknownSession,
    /// The directory of the session is gone, so there is nowhere to start it again.
    #[error("the directory of the session is gone: `{directory}`", directory = directory.display())]
    DirectoryGone { directory: PathBuf },
    /// The directory of the session cannot be reached, and may be there still.
    #[error("the directory of the session cannot be reached: {reason}")]
    DirectoryUnreachable { directory: PathBuf, reason: String },
    #[error("the tmux session could not be started: {reason}")]
    NotStarted { reason: String },
    /// tmux did not say in time whether it started, so it may run.
    #[error("whether the tmux session started is not known: {reason}")]
    NotKnown { reason: String },
    /// It was started again, and it runs; the session that names it could not be kept.
    #[error(
        "the tmux session `{terminal}` was started again, and the session could not be kept: {reason}"
    )]
    StartedNotKept { terminal: String, reason: String },
}

/// Why a shell was not started.
///
/// With `serde`: `{ "error": "not-started", "reason": "no server" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum StartShellError {
    /// The directory is no absolute path, or no directory is there.
    #[error("no shell starts in `{directory}`: {reason}", directory = directory.display())]
    DirectoryUnusable { directory: PathBuf, reason: String },
    /// It could not be started, or tmux could not say what runs.
    #[error("the shell did not start: {reason}")]
    NotStarted { reason: String },
    /// tmux did not say in time whether it started, so it may run.
    #[error("whether the shell started is not known: {reason}")]
    NotKnown { reason: String },
}

/// Why a tmux session was not shown.
///
/// With `serde`: `{ "error": "unknown-terminal" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum OpenTerminalError {
    /// No session of this machine has that ID.
    #[error("no session has that ID")]
    UnknownSession,
    /// tmux has no session of that name.
    #[error("no tmux session has that name")]
    UnknownTerminal,
    /// The directory of the session is gone, so there is nowhere to start it again.
    #[error("the directory of the session is gone: `{directory}`", directory = directory.display())]
    DirectoryGone { directory: PathBuf },
    /// The directory of the session cannot be reached, and may be there still.
    #[error("the directory of the session cannot be reached: {reason}")]
    DirectoryUnreachable { directory: PathBuf, reason: String },
    /// No shell starts there: the directory is no absolute path, or no directory is there.
    #[error("no shell starts in `{directory}`: {reason}", directory = directory.display())]
    DirectoryUnusable { directory: PathBuf, reason: String },
    /// The tmux session of the session was gone and could not be started again, a shell could not be started, or tmux could not say what runs.
    #[error("the tmux session could not be started: {reason}")]
    NotStarted { reason: String },
    /// tmux did not say in time whether it started, so it may run.
    #[error("whether the tmux session started is not known: {reason}")]
    NotKnown { reason: String },
    /// It was started again, and it runs; the session that names it could not be kept, and it was not shown.
    #[error(
        "the tmux session `{terminal}` was started again, and the session could not be kept: {reason}"
    )]
    StartedNotKept { terminal: String, reason: String },
    /// It runs, and the client is not there, or no terminal shows tmux.
    #[error("the tmux session could not be shown: {reason}")]
    NotShown { reason: String },
}

/// Why it is not known what runs in a session.
///
/// With `serde`: `{ "error": "unknown-session" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum WhatRunsError {
    #[error("no session has that ID")]
    UnknownSession,
    #[error("what runs in it is not known: {reason}")]
    NotKnown { reason: String },
}

/// Why the screen of a tmux session was not read.
///
/// With `serde`: `{ "error": "unknown-terminal" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ReadTerminalError {
    /// tmux has no session of that name.
    #[error("no tmux session has that name")]
    UnknownTerminal,
    #[error("the screen could not be read: {reason}")]
    NotRead { reason: String },
}
