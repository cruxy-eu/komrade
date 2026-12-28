//! The agent of a session: what it does, and the operation with which its hooks say so.

use komrade_control_api::Operation;
use komrade_kernel::SessionId;
use serde::{Deserialize, Serialize};

use crate::Sessions;
use crate::list::Timestamp;

/// The agent of a session, once it said what it does.
///
/// `{ "cli": "claude", "status": { "state": "blocked", "on": "permission" }, "since": "2026-12-28T09:15:00Z" }`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub cli: AgentCli,
    pub status: AgentState,
    /// When it came to that state.
    pub since: Timestamp,
}

/// An agent CLI that komrade starts. With `serde`: `"claude"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentCli {
    /// Claude Code.
    Claude,
}

/// What an agent does: the states of the Program Status Protocol, OSC 7501. With `serde`: `{ "state": "working" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum AgentState {
    /// It waits for my next prompt.
    Idle,
    /// A turn of it runs.
    Working,
    /// Its turn ended. It is so too when the agent exited since.
    Done,
    /// It cannot go on without me: `{ "state": "blocked", "on": "question" }`. `on` is missing when nothing says it.
    Blocked {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<BlockedOn>,
    },
    /// Its turn failed. It is so too when the agent exited since.
    Error,
}

/// What a blocked agent needs of me: the kinds of the Program Status Protocol. With `serde`: `"permission"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlockedOn {
    /// That I allow something.
    Permission,
    /// That I answer a question.
    Question,
    /// A login or a credential.
    Auth,
}

/// `report-agent`: something happened to the agent of the session `session`. `komrade hook` sends it, and so does
/// `komrade agent` when the agent starts and exits.
///
/// `{ "operation": "report-agent", "session": "a1b2c3d4", "cli": "claude", "at": "2026-12-28T09:15:00Z",
/// "event": { "kind": "became", "status": { "state": "working" } } }`
///
/// It holds nothing of what was said: no prompt, no message and nothing of a tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportAgent {
    pub session: SessionId,
    pub cli: AgentCli,
    /// When it happened. A report that a later one overtook changes nothing.
    pub at: Timestamp,
    pub event: AgentEvent,
}

/// What happened to an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AgentEvent {
    /// It starts: `{ "kind": "started" }`.
    Started,
    /// It is in another state now, or a helper of it is, which works by itself:
    /// `{ "kind": "became", "status": { "state": "working" }, "helper": "a7" }`.
    Became {
        status: AgentState,
        /// The ID that the agent CLI gave the helper.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        helper: Option<String>,
    },
    /// It exited: `{ "kind": "ended" }`.
    Ended,
}

impl Operation for ReportAgent {
    type Feature = Sessions;
    const NAME: &'static str = "report-agent";
    type Answer = Reported;
    type Error = ReportAgentError;
}

/// What a report came to: `"changed"` or `"unchanged"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reported {
    /// Something else is known of the agent now.
    Changed,
    /// It was known, or came too late.
    Unchanged,
}

/// Why a report was not taken.
///
/// With `serde`: `{ "error": "not-taken", "reason": "the disk is full" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ReportAgentError {
    #[error("what the agent does was not taken: {reason}")]
    NotTaken { reason: String },
}
