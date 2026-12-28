//! The Walkie Talkie: mail between the addresses of komrade, sans-IO.
//!
//! [`WalkieTalkie::handle`] takes what was asked, read and kept, and says what to read, what to keep and what to
//! answer. Mail is kept before anybody hears that it was sent. No subject and no body is in an event, in an error or
//! in a `Debug`.

mod addresses;
mod contracts;
mod events;
mod mailbox;
#[cfg(feature = "memory")]
mod memory;
mod message;
mod requests;
mod text;
mod walkie_talkie;

pub use addresses::{
    AddressBook, Addresses, AddressesError, Ended, FindAddressError, KnownProject, KnownWorkspace,
    KnownWorkspaces, Placed, Stands,
};
pub use contracts::{
    Among, InList, KeptSafehouse, ListFilter, MailBook, MailChanges, MailOf, MailStore,
    MailStoreError, MailStores, NewMessage,
};
pub use events::{Moved, MovedKind, WalkieTalkieEvent};
pub use mailbox::{Entry, Handed, Mailbox, MailboxError, Read, Wants};
#[cfg(feature = "memory")]
pub use memory::MemoryMailStore;
pub use message::{
    Comes, Draft, Holder, Kind, Message, MessageSummary, NotInSafehouse, Reader, Safehouse,
    SafehouseError, Says, Writer,
};
pub use requests::{
    Actor, Answer, Arrived, AskQuestion, CheckError, CheckMail, CheckedMail, HandedMessage,
    ListError, ListSafehouses, ListedSafehouse, ListedSafehouses, MessageReference, MyMail,
    MyMailError, Only, Reaches, ReadError, ReadSafehouse, Reference, ReplyToMessage, Request,
    SendError, SendMessage, Sent, Sought, Then, WaitsForMain, Whose,
};
pub use text::{
    Body, BodyError, Options, OptionsError, Question, QuestionError, ReplyBody, ReplyBodyError,
    RequestId, RequestIdError, Subject, SubjectError,
};
pub use walkie_talkie::{
    Input, Loaded, LoadedMailbox, LoadedMessage, LoadedSummary, MailConfig, Output, Ticket, ToSend,
    WalkieTalkie, Wanted,
};
