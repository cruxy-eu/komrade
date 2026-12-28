//! The messages of a daemon one after the other, for me alone: the operation that reads them, and the stream that says
//! when there is another one.
//!
//! The stream says where the newest message is, and `messages` has what comes after a position. So whoever follows the
//! stream and reads from where they are misses nothing, whatever became of the stream meanwhile.

use komrade_control_api::{Operation, Subject};
use komrade_kernel::{Address, SafehouseId, SessionId, WorkspaceAddress};
use serde::{Deserialize, Serialize};

use crate::operation::{gone, listed, several};
use crate::{Ended, Message, WalkieTalkie};

/// Some of the messages of a daemon. It means the same messages also after somebody was renamed.
///
/// `{ "scope": "session", "id": "a1b2c3d4" }`, and as the query of a stream `?scope=session&id=a1b2c3d4`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "kebab-case")]
pub enum Scope {
    Everything,
    /// What I sent and received.
    Mine,
    /// What a session sent and received, whatever it was called then.
    Session {
        id: SessionId,
    },
    /// What was sent to a workspace, and what its sessions sent and received while they were in it.
    Workspace {
        address: WorkspaceAddress,
    },
    /// What was sent from an address that nobody has any more, and to it.
    Address {
        address: Address,
    },
    Safehouse {
        id: SafehouseId,
    },
}

/// `messages`: reads the messages of a scope, the oldest first. It marks nothing, and is refused to a session.
///
/// `{ "operation": "messages", "of": { "typed": "claude@api" }, "since": { "last": 10 }, "most": 100 }`
///
/// `{ "operation": "messages", "of": { "scope": "everything" }, "since": { "after": 871 }, "most": 100 }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMessages {
    pub of: MessagesOf,
    pub since: Since,
    /// The daemon hands over 100 at most, and fewer when they are long.
    pub most: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MessagesOf {
    /// What an earlier answer said that an address means.
    Scope(Scope),
    /// Those of an address, as it was typed.
    Typed {
        typed: String,
        /// The workspace that a short form starts from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        near: Option<WorkspaceAddress>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Since {
    /// After this position, which is 0 for all of them.
    After(u64),
    /// As many of the last ones.
    Last(usize),
}

impl Operation for ListMessages {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "messages";
    type Answer = ListedMessages;
    type Error = MessagesError;
}

/// Messages that follow one another: none between them is left out, nor between the first one and `after`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedMessages {
    /// What to ask for from now on, and to follow.
    pub scope: Scope,
    /// What whoever it is about is called now. Missing when it is about nobody, or they have no address now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<Address>,
    pub after: u64,
    pub messages: Vec<KeptMessage>,
    /// How many more come after these.
    pub left: usize,
    /// The position of the newest message, whether it is among these or not. Missing when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newest: Option<u64>,
}

/// A message where the daemon keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptMessage {
    /// The number in its ID.
    pub position: u64,
    /// Missing when the daemon cannot read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum MessagesError {
    #[error("listening is for the user alone")]
    NotYours,
    #[error("nobody is at `{address}`{}", listed(". There is: ", nearest))]
    UnknownAddress {
        address: String,
        nearest: Vec<Address>,
    },
    #[error("{}", several(address, matches))]
    AmbiguousAddress {
        address: String,
        matches: Vec<Address>,
    },
    #[error("whom that address means is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    /// The workspace ended, and no mail of the address is kept.
    #[error("{}", gone(workspace, *how))]
    WorkspaceGone {
        workspace: WorkspaceAddress,
        how: Ended,
    },
    #[error("there is no safehouse `{safehouse}`")]
    NoSuchSafehouse { safehouse: SafehouseId },
    #[error("the mail could not be read: {reason}")]
    NotRead { reason: String },
}

/// The messages of a [`Scope`], as a subject: `/api/walkie-talkie/subjects/messages/stream?scope=everything`. No session
/// may follow it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Messages;

impl Subject for Messages {
    type Feature = WalkieTalkie;
    const KIND: &'static str = "messages";
    type Name = Scope;
    type State = Newest;
    type Change = NewestChange;
}

/// The live state of a scope: where its newest message is, and nothing of what it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Newest {
    /// Missing when there is no message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<u64>,
}

/// `{ "change": "newest", "position": 905 }`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum NewestChange {
    /// A message was sent, and this is where it is.
    Newest { position: u64 },
}
