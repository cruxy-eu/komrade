//! What the hooks of an agent ask, so that it gets its mail without asking for it.

use komrade_control_api::Operation;
use komrade_kernel::{Address, MessageId};
use serde::{Deserialize, Serialize};

use crate::{CheckError, Message, WalkieTalkie, WorkspaceNotKnown};

/// One start of an agent in the session that asks, by its process: whatever an agent runs has the token of its session
/// too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProcess {
    pub run: String,
    pub process: u32,
}

/// From a prompt to the end of what the agent does with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub conversation: String,
    pub prompt: String,
}

/// What an agent is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Moment {
    /// It was sent a prompt, which it did not read yet.
    Prompt,
    /// Its tools are done, and it goes on with what they brought.
    ToolBoundary,
    /// It is done, and read what it was given before. It is told that mail waits, and goes on to read it.
    TurnEnd,
}

/// Whether an agent reads what a [`TakeDelivery`] is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Takes {
    Mail,
    /// It only says that the agent went on after what it was handed before: its turn was held already.
    Nothing,
}

/// `take-delivery`: hands an agent its unread mail, and says that it went on after what it was handed before.
///
/// `{ "operation": "take-delivery", "agent": { "run": "…", "process": 4711 }, "turn": { "conversation": "…", "prompt":
/// "…" }, "moment": "tool-boundary", "takes": "mail", "order": 81230044, "characters": 8000 }`
///
/// What is handed over stays unread until a later one of the same turn, after a [`DeliveryPrinted`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeDelivery {
    pub agent: AgentProcess,
    pub turn: Turn,
    pub moment: Moment,
    pub takes: Takes,
    /// When this was, by a clock that every process of the machine reads and that nobody sets. It names the delivery.
    pub order: u64,
    /// How much text the agent takes at once. At least one message is handed over, cut to it.
    pub characters: usize,
}

impl Operation for TakeDelivery {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "take-delivery";
    type Answer = Delivery;
    type Error = DeliveryError;
}

/// What an agent is answered that takes its mail.
///
/// `{ "is": "unread", "address": "claude@kp/main", "messages": [{ "id": "msg-7f3a9c-813", "from": "claude@kp/api" }] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Delivery {
    Mail(HandedMail),
    /// Its turn would end, and goes on for this.
    Unread(Unread),
}

/// Mail that an agent is handed, or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandedMail {
    /// Whose mail it is.
    pub address: Address,
    pub messages: Vec<Message>,
    /// Those that are not handed over any more, because the agent was never seen to go on after them. They wait for a
    /// check. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given_before: Vec<MessageId>,
    /// Those that the daemon cannot read. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<MessageId>,
    /// What else is unread. Missing when nothing is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest: Option<Rest>,
    /// Missing when it is known whether the agent reads the mail to its workspace too, and when it was told before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_not_known: Option<WorkspaceNotKnown>,
}

/// Mail that waits for a check. The daemon may be unable to read some of it, which the check says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unread {
    /// Whose mail it is.
    pub address: Address,
    /// In the order in which they were kept.
    pub messages: Vec<UnreadMessage>,
}

/// It has no subject, which is what another agent wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadMessage {
    pub id: MessageId,
    /// What whoever wrote it was called then.
    pub from: Address,
}

/// What is unread and not in a delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "kebab-case")]
pub enum Rest {
    /// The next delivery has it, or some of it.
    ComesNext { messages: usize },
    /// The agent was given as much as one turn is.
    WaitsForACheck { messages: usize },
}

/// Why an agent was handed nothing. That is never the same as there being nothing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum DeliveryError {
    #[error("only the agent of a session is handed its mail")]
    NotASession,
    #[error("this is not the agent of the session")]
    NotItsAgent,
    #[error("it is not known whether this is the agent of the session: {reason}")]
    AgentNotKnown { reason: String },
    #[error("{error}")]
    Mail {
        #[serde(rename = "mail")]
        error: CheckError,
    },
}

/// `wait-to-wake`: asks whether an agent whose turn is over is to begin one for its mail. The daemon answers after some 20
/// seconds at most, and whoever waits asks again. It takes no mail.
///
/// `{ "operation": "wait-to-wake", "agent": { "run": "…", "process": 4711 }, "conversation": "…", "since": 81230044 }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitToWake {
    pub agent: AgentProcess,
    /// The one whose turn ended.
    pub conversation: String,
    /// When the process that waits began, by the clock of [`TakeDelivery::order`]. It names that process.
    pub since: u64,
}

impl Operation for WaitToWake {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "wait-to-wake";
    type Answer = Wake;
    type Error = DeliveryError;
}

/// What whoever waits to wake an agent is answered.
///
/// `{ "is": "now", "address": "claude@kp/main" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Wake {
    /// The agent begins a turn now, whose first hook hands it the mail for `address`.
    Now {
        address: Address,
    },
    NotYet,
    /// Another process waits for the same agent, which began later. This one ends.
    LetGo,
}

/// `delivery-printed`: says that a delivery was printed for the agent, which does not say that it read it.
///
/// `{ "operation": "delivery-printed", "agent": { "run": "…", "process": 4711 }, "taken": 81230044, "order": 81231502 }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryPrinted {
    pub agent: AgentProcess,
    /// The [`order`](TakeDelivery::order) with which it was taken.
    pub taken: u64,
    pub order: u64,
}

impl Operation for DeliveryPrinted {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "delivery-printed";
    type Answer = ();
    type Error = DeliveryError;
}
