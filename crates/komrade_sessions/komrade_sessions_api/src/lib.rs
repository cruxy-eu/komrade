//! What the sessions say over the control plane, as types of their own.
//!
//! The feature `sessions` serves the sessions of one machine as its live state, and starts, opens, renames and ends
//! them. `docs/specs/domains/sessions.md` says what a session is.
//!
//! | Type | Is |
//! |---|---|
//! | [`Sessions`] | The feature, as the types that travel for it. |
//! | [`SessionsOperation`] | Every operation of the sessions, as one value. |
//! | [`StartSession`], [`OpenSession`], [`RenameSession`], [`EndSession`] | The operations. |
//! | [`SessionList`], [`SessionListChange`] | The live state, and what one part of it is now. |
//! | [`Session`], [`Terminal`], [`Place`] | A session, a terminal that I started by hand, and where either lives. |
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

mod list;
mod operation;

use komrade_control_api::Feature;
/// The names that the sessions speak of, which their types carry.
pub use komrade_kernel::{KomradeName, SessionId, SessionName, WorkspaceAddress};

pub use list::{Place, Session, SessionList, SessionListChange, Terminal, TerminalState};
pub use operation::{
    EndSession, EndSessionError, OpenSession, OpenSessionError, Opened, RenameSession,
    RenameSessionError, SessionsOperation, StartSession, StartSessionError,
};

/// The sessions, as a feature of the control plane: `/api/sessions/operations` and `/api/sessions/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sessions;

impl Feature for Sessions {
    const NAME: &'static str = "sessions";
    type Operation = SessionsOperation;
    type State = SessionList;
    type Change = SessionListChange;
}
