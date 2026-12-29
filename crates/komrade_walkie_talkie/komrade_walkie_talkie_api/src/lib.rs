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
//! | [`Ask`] | Sends a question as an agent asks it, answered as [`Send`] is. |
//! | [`Asks`] | What a question says next to its words: the answers to choose from, and what its asker would do. |
//! | [`TakeBack`], [`WentOn`] | Settle a question of whoever asks, answered as [`Send`] is. |
//! | [`Reply`] | Replies to a message, answered as [`Send`] is. |
//! | [`Check`] | Hands over the unread mail of whoever asks, answered with [`Checked`]. |
//! | [`WaitForMail`] | Waits until some is there, answered with [`Waited`]. |
//! | [`TakeDelivery`] | Hands an agent its mail as it works, answered with [`Delivery`]. |
//! | [`DeliveryPrinted`] | Says that a delivery was printed for its agent. |
//! | [`ListSafehouses`] | Lists the safehouses of an address, answered with [`ListedSafehouses`]. |
//! | [`Read`] | Reads one safehouse, answered with [`ReadSafehouse`]. |
//! | [`ListMessages`] | Reads the messages of a [`Scope`] one after the other, for me alone, answered with [`ListedMessages`]. |
//! | [`Mark`] | Marks what I was shown of a safehouse as read, for me alone. |
//! | [`Messages`] | The kind of subject whose stream says that a scope has another message. |
//! | [`MyMail`], [`MyMailChange`] | The live state, and what one part of it is now. |
//! | [`MailText`] | What somebody wrote, whose `Debug` never says it. |

mod asks;
mod delivery;
mod messages;
mod mine;
mod operation;
mod text;

pub use asks::{Advice, Asks, Choice, Lacking, Undoing};
pub use delivery::{
    AgentProcess, Delivery, DeliveryError, DeliveryPrinted, HandedMail, Moment, Rest, TakeDelivery,
    Takes, Turn, Unread, UnreadMessage,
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
pub use mine::{MyMail, MyMailChange, Waiting, WentOnWithoutMe};
pub use operation::{
    Ask, Check, CheckError, Checked, Cut, Ended, Field, Kind, LastMessage, ListError,
    ListSafehouses, ListedSafehouse, ListedSafehouses, Mark, MarkAs, MarkError, Message, NotMarked,
    Only, Opener, Reaches, Read, ReadError, ReadSafehouse, Reply, Send, SendError, SendKind, Sent,
    TakeBack, Then, ToMark, ToMarkError, WaitForMail, Waited, WaitsForMain, WalkieTalkieOperation,
    WentOn, WorkspaceNotKnown, Writer,
};
pub use text::{
    MailReference, MailReferenceError, MailText, MessageReference, MessageReferenceError,
};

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
