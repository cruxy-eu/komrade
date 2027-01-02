//! What happened to the mail, for the features that hear of it. No event says what was written.

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MessageId, SafehouseId, SessionId};

use crate::message::Kind;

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
    /// The agent of `session` is in a turn, and [could not be woken](crate::Input::WhoCannotBeWoken) for its mail
    /// before.
    AgentWentOn { session: SessionId },
}

/// A message that went from one address to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub message: MessageId,
    pub safehouse: SafehouseId,
    pub from: Address,
    pub to: Address,
    pub kind: Kind,
    /// The message that it replies to, and `None` when it replies to none.
    pub replies_to: Option<MessageId>,
    pub at: DateTime<Utc>,
}
