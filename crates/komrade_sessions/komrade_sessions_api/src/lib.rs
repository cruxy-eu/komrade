//! What the sessions say over the control plane, as types of their own.
//!
//! `docs/specs/architecture/control-plane.md` describes [the sessions on the control plane](Sessions).
//! Of what that feature will serve, one operation is built: [opening a session](OpenSession).
//! Its live state, the fleet view, is not: until it is, the [`Fleet`] it serves holds nothing and never changes.
//!
//! | Type | Is |
//! |---|---|
//! | [`Sessions`] | The feature, as the types that travel for it. |
//! | [`SessionsOperation`] | Every operation of the sessions, as one value. |
//! | [`OpenSession`], [`Opened`], [`OpenSessionError`] | The operation `open-session`, what it did, and why it failed. |
//! | [`Fleet`], [`FleetChange`] | The live state, which holds nothing yet, and what one part of it is now, of which there is nothing yet. |
//!
//! ```
//! use komrade_control_api::OperationRequest;
//! use komrade_kernel::SessionId;
//! use komrade_sessions_api::OpenSession;
//!
//! let open = OpenSession { id: SessionId::from("a1b2c3d4") };
//! assert_eq!(
//!     serde_json::to_value(OperationRequest::new(&open))?,
//!     serde_json::json!({ "operation": "open-session", "id": "a1b2c3d4" }),
//! );
//! # Ok::<(), serde_json::Error>(())
//! ```

use komrade_control_api::{AnyOperation, Feature, Operation};
use serde::{Deserialize, Serialize};

/// What names a session, which [`OpenSession`] carries.
pub use komrade_kernel::SessionId;

/// The sessions, as a feature of the control plane: `/api/sessions/operations` and `/api/sessions/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sessions;

impl Feature for Sessions {
    const NAME: &'static str = "sessions";
    type Operation = SessionsOperation;
    type State = Fleet;
    type Change = FleetChange;
}

/// The fleet view, the live state of the sessions.
///
/// It is not built yet: it holds nothing, so its snapshot is `{}`, and it never changes.
/// The sessions and the machines come into it with the sessions feature, step 24 of `docs/specs/plan.md`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fleet {}

/// What one part of the fleet view is now. The fleet view holds nothing yet, so nothing of it changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FleetChange {}

/// Every operation of the sessions, as the server reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum SessionsOperation {
    OpenSession(OpenSession),
}

impl AnyOperation for SessionsOperation {
    const NAMES: &'static [&'static str] = &[OpenSession::NAME];
}

/// `open-session`: show the session `id` in my terminal.
///
/// `{ "operation": "open-session", "id": "a1b2c3d4" }`
///
/// The terminal that shows tmux switches to the session, and comes to the front.
/// A session whose tmux session is gone is started again in its worktree first.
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

/// What opening a session did: `"shown"` or `"started"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Opened {
    /// Its tmux session was there, and the terminal shows it.
    Shown,
    /// Its tmux session was gone: it was started again in its worktree, and the terminal shows it.
    Started,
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
