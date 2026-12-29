//! What can be asked of the Walkie Talkie, and what it answers.

use std::collections::BTreeSet;
use std::fmt;
use std::num::NonZeroU64;

use chrono::{DateTime, Utc};
use komrade_kernel::{
    Address, MessageId, SafehouseId, SessionAddress, SessionId, WorkspaceAddress,
};

use crate::addresses::FindAddressError;
use crate::asks::{Asks, Lacking, Why};
use crate::contracts::{KeptSafehouse, ScopePage, Since};
use crate::delivery::{Delivery, DeliveryError, DeliveryPrinted, Speaks, TakeDelivery};
use crate::message::{Message, NotClosedError, Says};
use crate::scope::Scope;
use crate::text::{Body, Question, ReplyBody, RequestId, Subject};
use crate::walkie_talkie::AddressesAsOf;

/// Who asks, as it was proven.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    Me,
    Session {
        id: SessionId,
        /// The address that it has now: none in no workspace.
        address: Option<SessionAddress>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Send(Box<SendMessage>),
    /// Sends a question as an agent asks it.
    Ask(Box<AskQuestion>),
    Settle(Box<SettleQuestion>),
    Reply(Box<ReplyToMessage>),
    Check(CheckMail),
    /// Whether that mail is there. It changes nothing, so whoever waits for mail and leaves took none.
    LookFor(Sought),
    /// The mail of an agent that works, which counts as read once it is seen to go on.
    Take {
        take: TakeDelivery,
        /// What [`Agents`](crate::Agents) said of who asks.
        speaks: Speaks,
        /// What [`mail_of`](crate::WalkieTalkie::mail_of) said before the addresses were asked for.
        addresses: AddressesAsOf,
    },
    Printed(DeliveryPrinted),
    List(ListSafehouses),
    Read(Reference),
    /// The messages of a scope one after the other, for me alone. It marks nothing.
    Hear(HearMail),
    /// Marks what I was shown of a safehouse as read, in my own mailbox alone. The same one again changes nothing.
    Mark(MarkRead),
    /// What of my mail is left to do, and what is new in it. It is the same whoever asks.
    Mine,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Sent(Result<Sent, SendError>),
    Checked(Result<CheckedMail, CheckError>),
    LookedFor(Result<Arrived, CheckError>),
    Delivered(Result<Delivery, DeliveryError>),
    /// To [`Request::Printed`], also when nothing is known of that delivery any more.
    PrintedNoted,
    Listed(Result<ListedSafehouses, ListError>),
    Read(Result<ReadSafehouse, ReadError>),
    Heard(Result<HeardMail, HearError>),
    Marked(Result<(), MarkError>),
    Mine(Result<MyMail, MyMailError>),
}

/// Sends a message, which opens a safehouse, or goes on in one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendMessage {
    pub request: RequestId,
    /// As it was typed: a short form is no [`Address`].
    pub to: String,
    /// The workspace that my own short forms start from. That of a session is known.
    pub near: Option<WorkspaceAddress>,
    pub says: Says,
    pub subject: Subject,
    pub body: Body,
    /// The safehouse that the sender is in and goes on in.
    pub within: Option<SafehouseId>,
}

/// Asks somebody something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskQuestion {
    pub request: RequestId,
    pub asked: Asked,
    pub question: Question,
    pub asks: Box<Asks>,
}

/// Who is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    Somebody {
        /// As in a [`SendMessage`], and what follows too.
        to: String,
        within: Option<SafehouseId>,
    },
    /// Whoever has an open question of the same asker, which this one takes the place of.
    InsteadOf {
        question: MessageReference,
        /// Who that is, when the asker says it.
        to: Option<String>,
    },
}

/// Says of an open question of whoever asks that they wait for its answer no more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettleQuestion {
    pub request: RequestId,
    pub question: MessageReference,
    pub settles: Settles,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settles {
    TakesBack {
        because: Option<Why>,
    },
    /// Refused for a question that said that the decision is final.
    WentOn {
        with: Why,
        /// The number of the answer that it is, when it is one that the question gives.
        took: Option<usize>,
    },
}

/// Replies to a message, which goes to whoever is at the other end of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyToMessage {
    pub request: RequestId,
    pub message: MessageReference,
    pub body: ReplyBody,
}

/// What names a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageReference {
    Id(MessageId),
    /// The number of a message of this daemon.
    Number(NonZeroU64),
}

impl MessageReference {
    pub(crate) fn names(&self, id: &MessageId) -> bool {
        match self {
            Self::Id(named) => named == id,
            Self::Number(number) => *number == id.number(),
        }
    }
}

impl From<MessageReference> for Reference {
    fn from(message: MessageReference) -> Self {
        match message {
            MessageReference::Id(id) => Self::Message(id),
            MessageReference::Number(number) => Self::Number(number),
        }
    }
}

impl fmt::Display for MessageReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(id) => id.fmt(f),
            Self::Number(number) => number.fmt(f),
        }
    }
}

/// A message that was kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub id: MessageId,
    pub safehouse: SafehouseId,
    /// Whom it is for, in full.
    pub to: Address,
    pub reaches: Reaches,
    /// The question or the escalation that it closes, as the first answer to it.
    pub closes: Option<MessageId>,
}

/// Who reads a message that was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reaches {
    Me,
    Session(SessionAddress),
    /// The session that it is for ended, so I alone can read it.
    SessionEnded(SessionAddress),
    /// The session that it is for has no address now, and reads its mail once it has one again.
    SessionWithoutAddress(SessionAddress),
    /// It is for a workspace that has no main session yet, so it waits for one.
    NobodyYet,
    /// The workspace that it is for ended, so I alone can read it.
    WorkspaceEnded,
    /// It was sent, and who reads it is not known now.
    NotKnown,
}

/// Why nothing was sent now.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    #[error("this session is in no workspace, so it has no address and sends no mail")]
    NoAddress,
    /// A question of mine is sent as any other message.
    #[error("only an agent asks: the user sends a question")]
    NotASession,
    #[error("{error}")]
    Address { error: FindAddressError },
    /// A question of an agent to me, which I cannot decide on from what it says. Nothing of it is remembered.
    #[error("the user cannot decide on this question from what it says")]
    GoesBack { lacks: Vec<Lacking> },
    #[error("which addresses there are is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    /// Also when the sender did not send or receive it.
    #[error("you have no message `{message}`")]
    NoSuchMessage { message: MessageReference },
    #[error("{error}")]
    NotClosed { error: NotClosedError },
    #[error("the question that it takes the place of was asked of `{asked}`")]
    AskedOfAnother { asked: Address },
    #[error("`{address}` is your own address")]
    ToYourself { address: Address },
    /// Also when the sender is not in it.
    #[error("you are in no safehouse `{safehouse}`")]
    NoSuchSafehouse { safehouse: SafehouseId },
    #[error(
        "you sent something else with the request `{request}` before: another message takes another ID"
    )]
    RequestUsed { request: RequestId },
    #[error(
        "this safehouse has {most} messages, and takes no more: start another one, or ask the user"
    )]
    SafehouseFull { most: usize },
    #[error(
        "{most} messages wait for `{address}`, and no more fit: write to somebody else, or ask the user"
    )]
    MailboxFull { address: Address, most: usize },
    #[error(
        "you sent {most} messages in a short time: the next one can be sent at {}",
        again_at.format("%H:%M:%S UTC")
    )]
    TooMany {
        most: usize,
        again_at: DateTime<Utc>,
    },
    /// It may be kept all the same: that a store failed does not say how far it came. The same request finds out.
    #[error("whether it was kept with the request `{request}` is not known: {reason}")]
    NotKept { request: RequestId, reason: String },
    /// It may have been sent by an earlier try.
    #[error("whether it was sent with the request `{request}` before could not be read: {reason}")]
    EarlierNotRead { request: RequestId, reason: String },
    /// An earlier try sent something, and what that was cannot be read any more. The same request never finds out.
    #[error("a message was sent with the request `{request}` before, and is damaged: {reason}")]
    EarlierDamaged { request: RequestId, reason: String },
    /// Something that it goes by is damaged, so nothing was sent, and nothing will be the next time.
    #[error("mail that this one goes by is damaged: {reason}")]
    NotRead { reason: String },
}

/// Which mail of whoever asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sought {
    /// Everything that is unread.
    Unread,
    /// The answers to a question that they asked, also when they were read before.
    AnswersTo(MessageId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrived {
    Yes,
    NotYet,
}

/// Hands over mail of whoever asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckMail {
    pub request: RequestId,
    pub sought: Sought,
    pub then: Then,
    /// How much text the reader takes. One message is always handed over.
    pub characters: usize,
}

/// What becomes of the messages that are handed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    MarkRead,
    LeaveUnread,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedMail {
    /// Whose mail it is.
    pub address: Address,
    pub messages: Vec<HandedMessage>,
    /// The questions among the messages whose answer nobody waits for any more.
    pub closed: Vec<MessageId>,
    /// The first ones that are there and that this build cannot read. They stay unread.
    pub unreadable: Vec<MessageId>,
    /// How many more of those there were among the mail that this check came to.
    pub more_unreadable: usize,
    /// How many more are unread.
    pub left: usize,
    /// Why the messages stay unread, when that could not be kept. They come again.
    pub not_marked: Option<String>,
    /// Why the mail to the workspace of whoever checks is not among this, when it is not known whether they read it, or
    /// what there is.
    pub workspace_not_known: Option<String>,
    /// What waits in the workspace of whoever checks for a main session, when none is known there.
    pub waits_for_main: Option<WaitsForMain>,
}

/// Unread mail to a workspace that has no main session as far as is known, so nobody there reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitsForMain {
    pub workspace: WorkspaceAddress,
    pub unread: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandedMessage {
    /// With the beginning of its body alone when it is `cut_of`.
    pub message: Message,
    /// How many characters its body has, when they are not all here.
    pub cut_of: Option<usize>,
}

impl HandedMessage {
    /// `message` with nothing of its body.
    pub(crate) fn without_body(message: Message) -> Self {
        Self::beginning(message, 0)
    }

    /// `message` with as much of its body as takes `most` characters where it is read.
    pub(crate) fn beginning(message: Message, most: usize) -> Self {
        let beginning = message.body.beginning(most);
        let characters = message.body.characters();
        Self {
            cut_of: (beginning.characters() < characters).then_some(characters),
            message: Message {
                body: beginning,
                ..message
            },
        }
    }
}

/// Why no mail was handed over. That is never the same as there being none.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckError {
    /// Also when somebody else asked it.
    #[error("you asked no question `{question}`")]
    NoSuchQuestion { question: MessageId },
    /// Whoever asked it closed it before anybody answered, so waiting for an answer never ends.
    #[error("nobody answers `{question}` any more: whoever asked it closed it with `{by}`")]
    NoAnswerComes { question: MessageId, by: MessageId },
    #[error("this session is in no workspace, so it has no address and gets no mail")]
    NoAddress,
    #[error("which addresses there are is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    /// What is kept is damaged, and is so the next time too.
    #[error("the mail could not be read: {reason}")]
    NotRead { reason: String },
    /// Where it is kept could not be read, which may be over the next time.
    #[error("the mail cannot be read now: {reason}")]
    NotReadNow { reason: String },
}

/// Lists the safehouses of an address, the one with the newest message first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListSafehouses {
    pub of: Whose,
    /// Those alone for which all of these hold.
    pub only: BTreeSet<Only>,
    pub most: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whose {
    /// Of whoever asks.
    Own,
    /// Of an address as it was typed, near a workspace.
    Of {
        address: String,
        near: Option<WorkspaceAddress>,
    },
    /// Those with a message that a scope holds, for me alone, with what is left for me to do in them.
    Within(Scope),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Only {
    Unread,
    /// Somebody waits for the address to answer or to act.
    Waiting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedSafehouses {
    /// Whose `unread` and `open_question` these are: mine in the safehouses of a scope.
    pub of: Address,
    pub safehouses: Vec<ListedSafehouse>,
    /// Those among them that are there and that this build cannot read.
    pub unreadable: Vec<SafehouseId>,
    /// Whether there are more than were asked for.
    pub more: bool,
    /// As in [`CheckedMail`].
    pub workspace_not_known: Option<String>,
}

/// A safehouse as one address has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedSafehouse {
    pub safehouse: KeptSafehouse,
    pub unread: usize,
    /// The oldest question in it that waits for an answer of that address.
    pub open_question: Option<MessageId>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListError {
    #[error("this session is in no workspace, so it has no address and no mail")]
    NoAddress,
    #[error("{error}")]
    Address { error: FindAddressError },
    #[error("which addresses there are is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    #[error("the mail of `{address}` is for the user alone")]
    NotYours { address: Address },
    #[error("listing the mail of a scope is for the user alone")]
    ScopeNotYours,
    #[error("the mail could not be read: {reason}")]
    NotRead { reason: String },
}

/// What names a safehouse: itself, or a message in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference {
    Safehouse(SafehouseId),
    Message(MessageId),
    /// The number of a message of this daemon.
    Number(NonZeroU64),
}

impl fmt::Display for Reference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Safehouse(id) => id.fmt(f),
            Self::Message(id) => id.fmt(f),
            Self::Number(number) => number.fmt(f),
        }
    }
}

/// A safehouse as far as whoever asked took part in it. I took part in every one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadSafehouse {
    pub id: SafehouseId,
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("this session is in no workspace, so it has no address and no mail")]
    NoAddress,
    #[error("which addresses there are is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    /// Also when whoever asks is not in it, so nobody learns what is there.
    #[error("you have no safehouse and no message `{named}`")]
    NotFound { named: String },
    #[error("the mail could not be read: {reason}")]
    NotRead { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HearMail {
    pub what: ToHear,
    pub since: Since,
    pub most: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToHear {
    /// An address as it was typed, with the workspace that a short form starts from.
    Address {
        address: String,
        near: Option<WorkspaceAddress>,
    },
    /// What an earlier answer said that the address means.
    Within(Scope),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeardMail {
    /// It stays the same when somebody is renamed, so whoever goes on listening names this and no address.
    pub scope: Scope,
    /// What whoever it is about is called now. None when it is about nobody, or they have no address.
    pub address: Option<Address>,
    pub page: ScopePage,
}

/// Why nothing can be listened to.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HearError {
    #[error("listening is for the user alone")]
    NotYours,
    #[error("{error}")]
    Address { error: FindAddressError },
    #[error("which addresses there are is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    #[error("there is no safehouse `{safehouse}`")]
    NoSuchSafehouse { safehouse: SafehouseId },
    #[error("the mail could not be read: {reason}")]
    NotRead { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkRead {
    Safehouse {
        safehouse: SafehouseId,
        /// The position of the last message that I was shown, so one that came since stays unread. A damaged one has no ID
        /// to name, and has a position.
        up_to: u64,
    },
    /// These alone, whatever else is unread in their safehouses.
    Messages { messages: Vec<MessageId> },
}

/// Why nothing is known to be marked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarkError {
    #[error("marking mail is for the user alone")]
    NotYours,
    #[error("which addresses there are is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    /// The mailbox is damaged, and is so the next time too.
    #[error("the mailbox could not be read: {reason}")]
    NotRead { reason: String },
    /// It may be marked the next time.
    #[error("it could not be marked now: {reason}")]
    NotMarked { reason: String },
}

/// My mailbox as a window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyMail {
    pub me: Address,
    /// How many messages to me I did not read.
    pub unread: usize,
    /// The messages that want an answer or an action of me, the oldest first. A question of a session that ended is
    /// not among them: nobody waits for its answer.
    pub waits: Vec<HandedMessage>,
    /// The questions to me whose asker went on without my answer, until I read that or answer all the same.
    pub went_on: Vec<WentOn>,
    /// Those with something unread or a question to me, and the newest of the others.
    pub safehouses: Vec<ListedSafehouse>,
    /// Those with something in them that belongs above, and that this build cannot read.
    pub unreadable: BTreeSet<SafehouseId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WentOn {
    pub question: HandedMessage,
    /// What its asker says that they did.
    pub said: Message,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MyMailError {
    #[error("which addresses there are is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    #[error("the mail could not be read: {reason}")]
    NotRead { reason: String },
}
