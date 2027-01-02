//! What the sessions say over the control plane, as types of their own.
//!
//! The feature `sessions` serves the sessions of one machine as its live state, and starts, opens, renames and ends
//! them. Next to them it lists, shows and reads the tmux sessions that I started by hand. `docs/specs/domains/sessions.md` says what a session is.
//!
//! | Type | Is |
//! |---|---|
//! | [`Sessions`] | The feature, as the types that travel for it. |
//! | [`SessionsOperation`] | Every operation of the sessions, as one value. |
//! | [`StartSession`], [`RenameSession`], [`SetMainSession`], [`EndSession`], [`PruneSessions`] | The operations on sessions. |
//! | [`StartTerminal`], [`OpenTerminal`], [`ReadTerminal`] | The operations on the terminal of a session, or on one that I started by hand. |
//! | [`WhatRuns`], [`Running`] | The operation that says whether ending a session loses anything. |
//! | [`Agent`], [`ReportAgent`] | What the agent of a session does, and the operation with which its hooks say so. |
//! | [`AgentToStart`], [`TakeAgentStart`] | The agent that a session starts with, and the operation with which the command that becomes it asks what to start it with. |
//! | [`TakeSessionToken`], [`WhoAmI`] | What a session proves with that a request comes from it, and whom the daemon takes the one who asks for. |
//! | [`SessionTerminal`], [`TerminalView`], [`TerminalEnd`] | The terminal of one session, whose stream carries bytes both ways, how a follower looks at it, and why it ended. |
//! | [`SessionList`], [`SessionListChange`] | The live state, and what one part of it is now. |
//! | [`Session`], [`Terminal`], [`Place`] | A session, a terminal that I started by hand, and where either lives. |
//!
//! ```
//! use komrade_control_api::OperationRequest;
//! use komrade_kernel::SessionId;
//! use komrade_sessions_api::{OpenTerminal, TerminalOf};
//!
//! let of = TerminalOf::Session { id: SessionId::from("a1b2c3d4") };
//! let open = OpenTerminal { of, client: None };
//! assert_eq!(
//!     serde_json::to_value(OperationRequest::new(&open))?,
//!     serde_json::json!({ "operation": "open-terminal", "of": { "kind": "session", "id": "a1b2c3d4" } }),
//! );
//! # Ok::<(), serde_json::Error>(())
//! ```

mod agent;
mod agent_start;
mod attached;
mod command_line;
mod list;
mod made_worktree;
mod names;
mod operation;
mod token;

use komrade_control_api::Feature;
/// The names that the sessions speak of, which their types carry.
pub use komrade_kernel::{KomradeName, SessionId, SessionName, WorkspaceAddress};

pub use agent::{
    Agent, AgentCli, AgentEvent, AgentState, BlockedOn, Conversation, ReportAgent,
    ReportAgentError, Reported, Speaker, WantsToRun,
};
pub use agent_start::{
    AgentStartTaken, AgentToStart, FirstMessage, FirstMessageError, ModelName, ModelNameError,
    StartSessionWithAgent, StartTicket, TakeAgentStart, TakeAgentStartError,
};
pub use attached::{
    Lasts, SessionTerminal, SessionTerminalName, Sizing, TerminalEnd, TerminalSize,
    TerminalSizeError, TerminalView,
};
pub use command_line::{CommandLine, CommandLineError};
pub use list::{
    Place, Session, SessionList, SessionListChange, SessionRole, StartedBy, Terminal,
    TerminalState, Timestamp, Window,
};
pub use made_worktree::{
    EndSessionWithWorktree, NestedRepository, StartSessionInWorktree, WorkToLose,
};
pub use names::{ClientName, ClientNameError, TerminalName, TerminalNameError};
pub use operation::{
    Caller, EndSession, EndSessionError, Lobby, OpenTerminal, OpenTerminalError, Opened,
    PruneSessions, PruneSessionsError, Pruned, ReadTerminal, ReadTerminalError, RenameSession,
    RenameSessionError, Running, Screen, SessionsOperation, SetMainSession, SetMainSessionError,
    StartSession, StartSessionError, StartShell, StartShellError, StartTerminal,
    StartTerminalError, StartedShell, StartedTerminal, TerminalOf, TerminalOutcome, WhatRuns,
    WhatRunsError,
};
pub use token::{SessionToken, TakeSessionToken, TakeSessionTokenError, WhoAmI, WhoAmIError};

/// The sessions, as a feature of the control plane: `/api/sessions/operations` and `/api/sessions/stream`, and next to
/// them the [terminal of each](SessionTerminal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sessions;

impl Feature for Sessions {
    const NAME: &'static str = "sessions";
    type Operation = SessionsOperation;
    type State = SessionList;
    type Change = SessionListChange;
}
