//! What the Walkie Talkie says over the control plane, as types of its own.
//!
//! The feature `walkie-talkie` sends and hands over mail between the addresses of a daemon. Whoever asks is the sender
//! or the reader: no operation has a field that says who it is. Its live state is my own mailbox, which no session may
//! follow.
//!
//! | Type | Is |
//! |---|---|
//! | [`WalkieTalkie`] | The feature, as the types that travel for it. |
//! | [`Send`] | Sends a message, answered with [`Sent`]. |
//! | [`Reply`] | Replies to a message, answered as [`Send`] is. |
//! | [`Check`] | Hands over the unread mail of whoever asks, answered with [`Checked`]. |
//! | [`WaitForMail`] | Waits until some is there, answered with [`Waited`]. |
//! | [`TakeDelivery`] | Hands an agent its mail as it works, answered with [`Delivery`]. |
//! | [`DeliveryPrinted`] | Says that a delivery was printed for its agent. |
//! | [`WaitToWake`] | Waits until an agent that does nothing is to begin a turn for its mail, answered with [`Wake`]. |
//! | [`ListSafehouses`] | Lists the safehouses of an address, answered with [`ListedSafehouses`]. |
//! | [`Read`] | Reads one safehouse, answered with [`ReadSafehouse`]. |
//! | [`ListMessages`] | Reads the messages of a [`Scope`] one after the other, for me alone, answered with [`ListedMessages`]. |
//! | [`Mark`] | Marks what I was shown of a safehouse as read, for me alone. |
//! | [`Messages`] | The kind of subject whose stream says that a scope has another message. |
//! | [`MyMail`], [`MyMailChange`] | The live state, and what one part of it is now. |
//! | [`WAITS_WITHIN`] | How long the daemon holds a request that waits. |
//! | [`MailText`] | What somebody wrote, whose `Debug` never says it. |

use std::time::Duration;

mod delivery;
mod messages;
mod mine;
mod operation;
mod text;

pub use delivery::{
    AgentProcess, Delivery, DeliveryError, DeliveryPrinted, HandedMail, Moment, Rest, TakeDelivery,
    Takes, Turn, Unread, UnreadMessage, WaitToWake, Wake,
};
use komrade_control_api::Feature;
/// The names that mail speaks of, which its types carry.
pub use komrade_kernel::{
    Address, MessageId, SafehouseId, SessionAddress, SessionId, WorkspaceAddress,
};
pub use messages::{
    KeptMessage, ListMessages, ListedMessages, Messages, MessagesError, MessagesOf, Newest,
    NewestChange, Scope, Since,
};
pub use mine::{MyMail, MyMailChange};
pub use operation::{
    Check, CheckError, Checked, Cut, Ended, Field, Kind, LastMessage, ListError, ListSafehouses,
    ListedSafehouse, ListedSafehouses, Mark, MarkAs, MarkError, Message, NotMarked, Only, Opener,
    Reaches, Read, ReadError, ReadSafehouse, RepliedTo, Reply, Send, SendError, SendKind, Sent,
    Then, ToMark, ToMarkError, WaitForMail, Waited, WaitsForMain, WalkieTalkieOperation,
    WorkspaceNotKnown, Writer,
};
pub use text::{
    MailReference, MailReferenceError, MailText, MessageReference, MessageReferenceError,
};

/// How long the daemon holds a [`WaitForMail`] and a [`WaitToWake`] at most, before it answers that nothing came. A client
/// gives such a request longer than that, or it takes a daemon that waits for one that gives no answer.
pub const WAITS_WITHIN: Duration = Duration::from_secs(20);

pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// Mail, as a feature of the control plane: `/api/walkie-talkie/operations` and `/api/walkie-talkie/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalkieTalkie;

impl Feature for WalkieTalkie {
    const NAME: &'static str = "walkie-talkie";
    type Operation = WalkieTalkieOperation;
    type State = MyMail;
    type Change = MyMailChange;
}
