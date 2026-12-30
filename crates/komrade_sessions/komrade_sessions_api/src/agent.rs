//! The agent of a session: what it does, and the operation with which its hooks say so.

use std::fmt;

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
    /// One that this client does not know, as a newer daemon may name.
    #[serde(other)]
    Unknown,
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

impl AgentState {
    /// Whether it needs me: it cannot go on without me, or its turn failed. One that is done does not. A failure that I
    /// looked at is no state of it any more: the daemon says idle then, or nothing.
    pub fn needs_me(self) -> bool {
        match self {
            Self::Blocked { .. } | Self::Error => true,
            Self::Idle | Self::Working | Self::Done => false,
        }
    }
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
/// `{ "operation": "report-agent", "session": "a1b2c3d4", "cli": "claude", "run": "1f-65a0", "process": 31,
/// "at": "2026-12-28T09:15:00Z", "order": 81250000,
/// "event": { "kind": "became", "status": { "state": "working" }, "who": "agent" } }`
///
/// It holds nothing of what was said: no prompt and no message. Of a tool it holds what an agent asks me to allow alone, and
/// that is in no live state of the sessions, which every session may follow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportAgent {
    pub session: SessionId,
    pub cli: AgentCli,
    /// Which start of an agent it is about. No other start has this ID.
    pub run: String,
    /// The process ID of the agent that says it. What an agent says that this one runs is not taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<u32>,
    /// When it happened, by the clock on the wall.
    pub at: Timestamp,
    /// When it happened, by a clock of the machine that nobody sets. A report that a later one overtook changes nothing.
    pub order: u64,
    /// What the agent CLI calls the conversation that it is in, once something was said in it. What was said is not here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
    /// What the agent asks me to allow, when it waits for a permission and says that: `"cargo test"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wants: Option<WantsToRun>,
    pub event: AgentEvent,
}

/// The command that an agent wants to run, or the tool that it wants to use and on what: `"Edit(src/lib.rs)"`. With `serde`
/// it is that text.
///
/// Its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WantsToRun(String);

impl WantsToRun {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for WantsToRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WantsToRun({} bytes)", self.0.len())
    }
}

/// A conversation that an agent CLI can go on with: `{ "cli": "claude", "id": "7c41e0b2" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub cli: AgentCli,
    /// What the agent CLI calls it.
    pub id: String,
}

/// What happened to an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AgentEvent {
    /// It starts: `{ "kind": "started" }`.
    Started,
    /// `who` is in another state now:
    /// `{ "kind": "became", "status": { "state": "working" }, "who": { "helper": "a7" } }`.
    Became { status: AgentState, who: Speaker },
    /// It is there and waits for a prompt, unless it said something already: `{ "kind": "opened" }`.
    Opened,
    /// Something waits for me, and whether the agent or a helper of it is not said. It counts when nothing is blocked:
    /// `{ "kind": "waits", "on": "permission" }`.
    Waits { on: BlockedOn },
    /// It exited: `{ "kind": "ended" }`.
    Ended,
}

/// Whose state a report says. With `serde`: `"agent"`, `"agent-alone"` or `{ "helper": "a7" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Speaker {
    /// The agent itself. What its helpers do is not said.
    Agent,
    /// The agent itself, and no helper of it waits for me any more.
    AgentAlone,
    /// A helper of the agent, which works by itself, by the ID that the agent CLI gave it.
    Helper(String),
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
