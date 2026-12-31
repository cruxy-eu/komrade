//! Starting a workspace with its first session, as one operation over two features.
//!
//! It puts an operation of the workspaces and one of the sessions together, and names the types of both as they are.
//! There is no state, no event and no rule here: what may start is up to those two. The daemon carries it out, and only
//! the daemon and its clients depend on this crate.

use komrade_control_api::{AnyOperation, Feature, Operation};
use komrade_sessions_api::{AgentToStart, CommandLine, Session, StartSessionError};
use komrade_workspaces_api::{StartWorkspace, StartWorkspaceError, Workspace};
use serde::{Deserialize, Serialize};

/// What serves the operation, because each belongs to a feature. It has no live state, and nobody may follow it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Start;

impl Feature for Start {
    const NAME: &'static str = "start";
    type Operation = StartOperation;
    type State = ();
    type Change = ();
}

/// Any operation of the feature, as one value: what a server reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum StartOperation {
    StartWorkspaceWithSession(StartWorkspaceWithSession),
}

impl AnyOperation for StartOperation {
    const NAMES: &'static [&'static str] = &[StartWorkspaceWithSession::NAME];
}

/// `start-workspace-with-session`: make a workspace, and then start a session in it. Answered with both once the session
/// started.
///
/// `{ "operation": "start-workspace-with-session", "workspace": { "project": "kp", "prompt": "Fix the inbox" },
/// "runs": { "kind": "agent", "agent": { "cli": "claude", "message": "Fix the inbox" } } }`
///
/// A workspace without a session is [`StartWorkspace`] alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartWorkspaceWithSession {
    /// Its `first_session` counts for nothing here: that one would start next to this session.
    pub workspace: StartWorkspace,
    pub runs: Runs,
}

impl Operation for StartWorkspaceWithSession {
    type Feature = Start;
    const NAME: &'static str = "start-workspace-with-session";
    type Answer = StartedWithSession;
    type Error = StartWithSessionError;
}

/// What the session runs, in my shell. Its directory and its place are those of the workspace.
///
/// With `serde`: `{ "kind": "shell" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Runs {
    /// My shell alone.
    Shell,
    Command {
        command: CommandLine,
    },
    /// What the agent is told first is in `agent`. It is often another text than the prompt of the workspace, and it is
    /// not kept.
    Agent {
        agent: AgentToStart,
    },
}

/// A workspace that was made, with the session that started in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartedWithSession {
    pub workspace: Workspace,
    pub session: Session,
}

/// Which of the two steps failed. Nothing is tried again, and nothing that was made is taken back.
///
/// With `serde`: `{ "error": "not-made", "why": { "error": "name-taken", "workspace": "kp/fix-inbox" } }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum StartWithSessionError {
    /// The workspaces refused, or could not finish, and no session was started. After [`StartWorkspaceError::NotFinished`]
    /// a part of the workspace is there.
    #[error("{error}")]
    NotMade {
        #[serde(rename = "why")]
        error: Box<StartWorkspaceError>,
    },
    /// The workspace is there and stays, without a session: this machine has no directory of it to start one in.
    #[error("the workspace `{}` is there, without a session: it has no directory on this machine", workspace.address)]
    NoDirectory { workspace: Box<Workspace> },
    /// The workspace is there and stays. Whether a session is there too, `error` says.
    #[error("the workspace `{}` is there, but its session did not start as asked: {error}", workspace.address)]
    SessionNotStarted {
        workspace: Box<Workspace>,
        #[serde(rename = "why")]
        error: StartSessionError,
    },
}
