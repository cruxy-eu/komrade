//! What a session proves with that a request comes from it, and what the daemon takes the one who asks for.

use komrade_control_api::{Actor, Operation, Token};
use komrade_kernel::{SessionAddress, SessionId};
use serde::{Deserialize, Serialize};

use crate::Sessions;

/// `take-session-token`: what the session `session` proves with that a request comes from it. Answered with the same
/// token each time: it holds for as long as the session has a record, also once it has another name.
///
/// `{ "operation": "take-session-token", "session": "a1b2c3d4" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeSessionToken {
    pub session: SessionId,
}

/// What came of [`TakeSessionToken`]. Its `Debug` does not say the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionToken {
    pub token: Token,
    /// The address of the session as it is now. A free session has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<SessionAddress>,
}

/// Why a session got no token. With `serde`, a map with an `error` key that names the variant.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum TakeSessionTokenError {
    #[error("komrade has no such session")]
    UnknownSession,
    #[error("the session got no token: {reason}")]
    NotGiven { reason: String },
}

impl Operation for TakeSessionToken {
    type Feature = Sessions;
    const NAME: &'static str = "take-session-token";
    type Answer = SessionToken;
    type Error = TakeSessionTokenError;
}

/// `who-am-i`: whom the daemon takes the one who asks for, by the token that came with the request.
///
/// `{ "operation": "who-am-i" }`, answered with `{ "actor": "me" }` without one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhoAmI {}

/// Nothing keeps the daemon from saying it: a token that does not hold never reaches the sessions.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum WhoAmIError {}

impl Operation for WhoAmI {
    type Feature = Sessions;
    const NAME: &'static str = "who-am-i";
    type Answer = Actor;
    type Error = WhoAmIError;
}
