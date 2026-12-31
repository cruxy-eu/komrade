//! The Walkie Talkie: mail between the addresses of komrade, sans-IO.
//!
//! [`WalkieTalkie::handle`] takes what was asked, read and kept, and says what to read, what to keep and what to
//! answer. Mail is kept before anybody hears that it was sent. No subject and no body is in an event, in an error or
//! in a `Debug`.

mod addresses;
mod contracts;
mod delivery;
mod events;
mod mailbox;
#[cfg(feature = "memory")]
mod memory;
mod message;
mod requests;
mod scope;
mod text;
mod waking;
mod walkie_talkie;

pub use addresses::{
    AddressBook, Addresses, AddressesError, Ended, FindAddressError, KnownProject, KnownWorkspace,
    KnownWorkspaces, Placed, Stands,
};
pub use contracts::{
    Among, InList, KeptAt, KeptReplies, KeptReply, KeptSafehouse, LastMessage, LastOf, ListFilter,
    ListOf, MailBook, MailChanges, MailOf, MailStore, MailStoreError, MailStores, NewMessage,
    Origin, ScopePage, Since,
};
pub use delivery::{
    AgentProcess, AgentRuns, Agents, Delivery, DeliveryError, DeliveryLimits, DeliveryPrinted,
    HandedMail, KnownDelivery, Moment, Rest, Speaks, TakeDelivery, Takes, Turn, Unread,
    UnreadMessage,
};
pub use events::{Moved, WalkieTalkieEvent};
/// What a sender calls one request. It is the kernel's, because review keeps the request of what it hands out.
pub use komrade_kernel::{RequestId, RequestIdError};
pub use mailbox::{Entry, Handed, Mailbox, MailboxError, Wakes};
#[cfg(feature = "memory")]
pub use memory::MemoryMailStore;
pub use message::{
    Draft, Envelope, Follows, Holder, Kind, Message, MessageSummary, NotInSafehouse, OpenToReply,
    Reader, RepliedTo, Safehouse, SafehouseError, Writer,
};
pub use requests::{
    Actor, Answer, Arrived, CheckError, CheckMail, CheckedMail, HandedMessage, HearError, HearMail,
    HeardMail, ListError, ListSafehouses, ListedSafehouse, ListedSafehouses, MarkError, MarkRead,
    MessageReference, MyMail, MyMailError, Only, Reaches, ReadError, ReadSafehouse, Reference,
    ReplyToMessage, Request, SendError, SendMessage, Sent, Sought, Then, ToHear, Wait,
    WaitsForMain, Whose,
};
pub use scope::{Filed, Scope};
pub use text::{Body, BodyError, ReplyBody, ReplyBodyError, Subject, SubjectError};
pub use waking::{KnownWake, NotWoken, Resting, Rests, Silent, WaitToWake, Wake};
pub use walkie_talkie::{
    AddressesAsOf, Input, Loaded, LoadedMailbox, LoadedMessage, MailConfig, Output, Ticket, ToSend,
    WalkieTalkie, Wanted, WhoLooks,
};
