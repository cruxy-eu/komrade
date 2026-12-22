//! The operations of the sessions, each with its answer and its error.

use std::path::PathBuf;

use komrade_control_api::{AnyOperation, Operation};
use komrade_kernel::{SessionId, SessionName};
use serde::{Deserialize, Serialize};

use crate::Sessions;
use crate::list::{Place, Session};

/// Every operation of the sessions, as the server reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum SessionsOperation {
    StartSession(StartSession),
    OpenSession(OpenSession),
    RenameSession(RenameSession),
    EndSession(EndSession),
}

impl AnyOperation for SessionsOperation {
    const NAMES: &'static [&'static str] = &[
        StartSession::NAME,
        OpenSession::NAME,
        RenameSession::NAME,
        EndSession::NAME,
    ];
}

/// `start-session`: start a session in a directory that is there, with my shell in it. Answered with the session.
///
/// `{ "operation": "start-session", "directory": "/home/tom/notes", "name": "notes" }`
///
/// It makes no worktree, and nothing shows it: [`OpenSession`] does.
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
}

impl Operation for StartSession {
    type Feature = Sessions;
    const NAME: &'static str = "start-session";
    type Answer = Session;
    type Error = StartSessionError;
}

/// `open-session`: show the session `id` in my terminal.
///
/// `{ "operation": "open-session", "id": "a1b2c3d4" }`
///
/// The terminal that shows tmux switches to the session, and comes to the front.
/// A session whose tmux session is gone is started again in its directory first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenSession {
    pub id: SessionId,
}

impl Operation for OpenSession {
    type Feature = Sessions;
    const NAME: &'static str = "open-session";
    type Answer = Opened;
    type Error = OpenSessionError;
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

/// `end-session`: end the session `id`, with what runs in it. Its directory stays, also when it is a worktree.
/// Answered with the session as it was.
///
/// `{ "operation": "end-session", "id": "a1b2c3d4" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndSession {
    pub id: SessionId,
}

impl Operation for EndSession {
    type Feature = Sessions;
    const NAME: &'static str = "end-session";
    type Answer = Session;
    type Error = EndSessionError;
}

/// What opening a session did: `"shown"` or `"started"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Opened {
    /// Its tmux session was there, and the terminal shows it.
    Shown,
    /// Its tmux session was gone: it was started again in its directory, and the terminal shows it.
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
    /// Its tmux session could not be started, or the session could not be kept.
    #[error("the session did not start: {reason}")]
    NotStarted { reason: String },
}

/// Why a session was not opened.
///
/// With `serde`: `{ "error": "unknown-session" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum OpenSessionError {
    /// No session of this machine has that ID.
    #[error("no session has that ID")]
    UnknownSession,
    /// The worktree of the session is gone, so there is nowhere to start it again.
    #[error("the worktree of the session is gone")]
    WorktreeGone,
    /// Its tmux session was gone, and could not be started again.
    #[error("the session could not be started")]
    NotStarted,
    /// Its tmux session was gone and was started again, and it runs; the session that names it could not be kept, and
    /// it was not shown.
    #[error("the session was started again, and could not be kept")]
    StartedNotKept,
    /// No terminal shows tmux, so there is none to switch to the session.
    #[error("no terminal shows tmux")]
    NoTerminal,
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
    /// The session could not be forgotten, and runs on.
    #[error("the session did not end: {reason}")]
    NotEnded { reason: String },
}
