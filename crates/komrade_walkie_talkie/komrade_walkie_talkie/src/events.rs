//! What happened to the mail, for the features that hear of it. No event says what was written.

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MessageId, SafehouseId, SessionId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WalkieTalkieEvent {
    /// The side of the sender kept a message.
    MessageSent(Moved),
    /// The side of the recipient kept it.
    MessageArrived(Moved),
    /// Its recipient was handed it, for the first time: the agent of `session`, or I.
    MessageHandedOver {
        message: MessageId,
        to: Address,
        session: Option<SessionId>,
        at: DateTime<Utc>,
    },
}

/// A message that went from one address to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub message: MessageId,
    pub safehouse: SafehouseId,
    pub from: Address,
    pub to: Address,
    pub kind: MovedKind,
    pub at: DateTime<Utc>,
}

/// The kind of a message, without the answers that a question gives to choose from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovedKind {
    Note,
    Question,
    Answer,
    Escalation,
}
