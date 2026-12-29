//! The Walkie Talkie: mail between the addresses of komrade, sans-IO.
//!
//! [`WalkieTalkie::handle`] takes what was asked, read and kept, and says what to read, what to keep and what to
//! answer. Mail is kept before anybody hears that it was sent. No subject and no body is in an event, in an error or
//! in a `Debug`.

mod addresses;
mod asks;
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
mod walkie_talkie;

pub use addresses::{
    AddressBook, Addresses, AddressesError, Ended, FindAddressError, KnownProject, KnownWorkspace,
    KnownWorkspaces, Placed, Stands,
};
pub use asks::{
    Advice, Asks, AsksError, Choice, Choices, ChoicesError, HoldsUp, HoldsUpError, Lacking,
    Undoing, Why, WhyError,
};
pub use contracts::{
    Among, InList, KeptAt, KeptSafehouse, LastMessage, LastOf, ListFilter, ListOf, MailBook,
    MailChanges, MailOf, MailStore, MailStoreError, MailStores, NewMessage, ScopePage, Since,
};
pub use delivery::{
    AgentProcess, Agents, Delivery, DeliveryError, DeliveryLimits, DeliveryPrinted, HandedMail,
    Moment, Rest, Speaks, TakeDelivery, Takes, Turn, Unread, UnreadMessage,
};
pub use events::{Moved, WalkieTalkieEvent};
pub use mailbox::{Entry, Handed, Mailbox, MailboxError, Read, Wants};
#[cfg(feature = "memory")]
pub use memory::MemoryMailStore;
pub use message::{
    BareKind, Comes, Draft, Holder, Kind, Message, MessageSummary, NotClosedError, NotInSafehouse,
    Reader, Safehouse, SafehouseError, Says, Settled, Writer,
};
pub use requests::{
    Actor, Answer, Arrived, AskQuestion, Asked, CheckError, CheckMail, CheckedMail, HandedMessage,
    HearError, HearMail, HeardMail, ListError, ListSafehouses, ListedSafehouse, ListedSafehouses,
    MarkError, MarkRead, MessageReference, MyMail, MyMailError, Only, Reaches, ReadError,
    ReadSafehouse, Reference, ReplyToMessage, Request, SendError, SendMessage, Sent,
    SettleQuestion, Settles, Sought, Then, ToHear, WaitsForMain, WentOn, Whose,
};
pub use scope::{Filed, Scope};
pub use text::{
    Body, BodyError, Question, QuestionError, ReplyBody, ReplyBodyError, RequestId, RequestIdError,
    Subject, SubjectError,
};
pub use walkie_talkie::{
    AddressesAsOf, Input, KnownMail, Loaded, LoadedMailbox, LoadedMessage, MailConfig, Output,
    Ticket, ToSend, WalkieTalkie, Wanted,
};
