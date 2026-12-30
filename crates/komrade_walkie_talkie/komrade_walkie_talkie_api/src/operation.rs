use std::collections::BTreeSet;
use std::fmt;

use komrade_control_api::{AnyOperation, Operation};
use komrade_kernel::{Address, MessageId, SafehouseId, SessionAddress, WorkspaceAddress};
use serde::{Deserialize, Serialize};

use crate::delivery::{DeliveryPrinted, TakeDelivery, WaitToWake};
use crate::messages::{ListMessages, MessagesOf};
use crate::{MailReference, MailText, MessageReference, Timestamp, WalkieTalkie};

/// Every operation of the Walkie Talkie, as one value: what a server reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum WalkieTalkieOperation {
    Send(Send),
    Reply(Reply),
    Check(Check),
    WaitForMail(WaitForMail),
    TakeDelivery(TakeDelivery),
    DeliveryPrinted(DeliveryPrinted),
    WaitToWake(WaitToWake),
    Safehouses(ListSafehouses),
    Read(Read),
    Messages(ListMessages),
    Mark(Mark),
}

impl AnyOperation for WalkieTalkieOperation {
    const NAMES: &'static [&'static str] = &[
        Send::NAME,
        Reply::NAME,
        Check::NAME,
        WaitForMail::NAME,
        TakeDelivery::NAME,
        DeliveryPrinted::NAME,
        WaitToWake::NAME,
        ListSafehouses::NAME,
        Read::NAME,
        ListMessages::NAME,
        Mark::NAME,
    ];
}

/// `send`: sends a message.
///
/// `{ "operation": "send", "request": "r-8f2k1q9z", "to": "claude@api", "type": "note", "subject": "…", "body": "…" }`
///
/// A field that the daemon does not know is refused, and never dropped: what somebody meant to say would be missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Send {
    /// Made by the client for one message. The same one again has the first answer, and sends nothing more.
    pub request: String,
    /// The address as it was typed, a short form too.
    pub to: String,
    #[serde(rename = "type")]
    pub kind: SendKind,
    pub subject: MailText,
    #[serde(default, skip_serializing_if = "MailText::is_empty")]
    pub body: MailText,
    /// The workspace that my own short forms start from. That of a session is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<WorkspaceAddress>,
    /// The safehouse that it goes on in, which the sender is in. A new one without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#in: Option<SafehouseId>,
}

impl Operation for Send {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "send";
    type Answer = Sent;
    type Error = SendError;
}

/// What a new message can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SendKind {
    Note,
    Escalation,
}

/// `reply`: replies to a message, which goes to whoever wrote it, or to whom one's own message went.
///
/// `{ "operation": "reply", "request": "r-55e0aa21", "message": "msg-7f3a9c-813", "body": "…" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
// What a later version asks for in a field must not be left out in silence.
#[serde(deny_unknown_fields)]
pub struct Reply {
    /// As in [`Send`].
    pub request: String,
    /// One that whoever replies sent or received. I reply to any.
    pub message: MessageReference,
    pub body: MailText,
}

impl Operation for Reply {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "reply";
    type Answer = Sent;
    type Error = SendError;
}

/// What a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Note,
    Escalation,
    /// A kind of a later version, whose message is readable all the same.
    #[serde(other)]
    Unknown,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Note => "note",
            Self::Escalation => "escalation",
            Self::Unknown => "unknown",
        })
    }
}

/// A message that was kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    pub id: MessageId,
    pub safehouse: SafehouseId,
    /// In full.
    pub to: Address,
    pub reaches: Reaches,
}

/// Who reads a message that was sent.
///
/// `{ "state": "session", "session": "claude@kp/0.19/api" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Reaches {
    Me,
    Session {
        session: SessionAddress,
    },
    /// The session is there and no agent that komrade started runs in it, so it waits for one that starts there.
    NoAgent {
        session: SessionAddress,
    },
    /// The session that it is for ended, so the user alone can read it.
    SessionEnded {
        session: SessionAddress,
    },
    /// The session that it is for has no address now, and reads its mail once it has one again.
    SessionWithoutAddress {
        session: SessionAddress,
    },
    /// It is for a workspace in which no main session is known yet, so it waits for one.
    NobodyYet,
    /// The workspace that it is for ended, so the user alone can read it.
    WorkspaceEnded,
    /// It was sent, and who reads it is not known now.
    NotKnown,
    /// Somebody that a later version tells of. The message was sent all the same.
    #[serde(other)]
    Unknown,
}

/// Why nothing was sent now.
///
/// `{ "error": "unknown-address", "address": "claude@apy", "nearest": ["claude@kp/0.19/api"] }`
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum SendError {
    #[error("this session is in no workspace, so it has no address and sends no mail")]
    NoAddress,
    #[error("{}", not_known(address, nearest))]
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
    #[error("{}", gone(workspace, *how))]
    WorkspaceGone {
        workspace: WorkspaceAddress,
        how: Ended,
    },
    #[error("that is your own address")]
    ToYourself,
    #[error(
        "an escalation goes to another agent, and the user would not see it: ask them with `komrade ask`"
    )]
    EscalationToUser,
    /// Also when the sender neither sent nor received it, so nobody learns what is there.
    #[error("you have no message `{message}`")]
    NoSuchMessage { message: MessageReference },
    /// Also when the sender is not in it.
    #[error("you are in no safehouse `{safehouse}`")]
    NoSuchSafehouse { safehouse: SafehouseId },
    /// The reason never repeats what was written.
    #[error("the {field} cannot be sent: {reason}")]
    NotValid { field: Field, reason: String },
    #[error(
        "you sent something else with the request `{request}` before: another message takes another ID"
    )]
    RequestUsed { request: String },
    #[error(
        "this safehouse has {most} messages, and takes no more: start another one, or ask the user"
    )]
    SafehouseFull { most: usize },
    #[error("{most} messages wait there, and no more fit: write to somebody else, or ask the user")]
    MailboxFull { most: usize },
    #[error(
        "you sent {most} messages in a short time: the next one can be sent at {}",
        again_at.format("%H:%M:%S UTC")
    )]
    TooMany { most: usize, again_at: Timestamp },
    /// It may be kept all the same. The same request finds out.
    #[error("whether it was kept with the request `{request}` is not known: {reason}")]
    NotKept { request: String, reason: String },
    /// An earlier try with the same request may have sent it.
    #[error("whether it was sent with the request `{request}` before could not be read: {reason}")]
    EarlierNotRead { request: String, reason: String },
    /// An earlier try with the same request sent something that cannot be read any more. The same request never finds out.
    #[error("a message was sent with the request `{request}` before, and is damaged: {reason}")]
    EarlierDamaged { request: String, reason: String },
    /// Nothing was sent, and nothing will be the next time.
    #[error("mail that this one goes by is damaged: {reason}")]
    NotRead { reason: String },
}

/// What of a message cannot be as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Field {
    Request,
    Subject,
    Body,
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Request => "ID of the request",
            Self::Subject => "subject",
            Self::Body => "body",
        })
    }
}

/// How a workspace ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ended {
    Archived,
    Removed,
}

/// `check`: hands over the unread mail of whoever asks, the oldest first.
///
/// `{ "operation": "check", "request": "r-0d4f7b12", "then": "mark-read", "characters": 24000 }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// Made by the client for one check. The same one again has the same messages.
    pub request: String,
    /// The message of whoever asks to which the replies alone are handed over, also when they were read before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies_to: Option<MessageId>,
    pub then: Then,
    /// How much text the reader takes. At least one message is handed over.
    pub characters: usize,
}

/// What becomes of the messages that are handed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Then {
    MarkRead,
    LeaveUnread,
}

impl Operation for Check {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "check";
    type Answer = Checked;
    type Error = CheckError;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    /// Whose mail it is.
    pub address: Address,
    pub messages: Vec<Message>,
    /// The first ones that are there and that the daemon cannot read. They stay unread. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<MessageId>,
    /// How many more of those there are than are named. Missing when there is none.
    #[serde(default, skip_serializing_if = "is_none_more")]
    pub more_unreadable: usize,
    /// How many more are unread.
    pub left: usize,
    /// Missing when the messages count as read, or were to stay unread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_marked: Option<NotMarked>,
    /// Missing when it is known whether whoever checks reads the mail to their workspace too: that is among this then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_not_known: Option<WorkspaceNotKnown>,
    /// Missing when a main session is known in the workspace of whoever checks, and when nothing waits for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits_for_main: Option<WaitsForMain>,
}

/// Unread mail to a workspace that has no main session as far as the daemon knows, so nobody there reads it yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitsForMain {
    pub workspace: WorkspaceAddress,
    pub unread: usize,
}

/// Why the mail to the workspace of a session, which its main session reads, is not there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceNotKnown {
    pub reason: String,
}

fn is_none_more(count: &usize) -> bool {
    *count == 0
}

/// Why messages that were handed over stay unread, and come again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotMarked {
    pub reason: String,
}

/// A message, as whoever may read it gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub safehouse: SafehouseId,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub from: Address,
    /// As the daemon knows it, and never as the message says.
    pub written_by: Writer,
    pub to: Address,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_reply_to: Option<RepliedTo>,
    /// In the words of whoever wrote it. Missing in a reply: `safehouses` says what its safehouse is about, and who said
    /// that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<MailText>,
    pub body: MailText,
    pub sent_at: Timestamp,
    /// Missing when the body is whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Cut>,
}

/// The message that a reply is to. One that is only sent into the same safehouse is no reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepliedTo {
    pub message: MessageId,
    /// Who wrote that one, as they were called then.
    pub from: Address,
}

/// Who opened a safehouse, and so wrote its subject.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opener {
    /// What they were called then.
    pub from: Address,
    pub written_by: Writer,
}

/// That only the beginning of a body is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    /// How many characters the whole body has.
    pub of: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Writer {
    /// Whoever sent it with the token of a session.
    Agent,
    /// The user of the machine.
    User,
    /// A writer of a later version.
    #[serde(other)]
    Unknown,
}

/// `wait-for-mail`: waits until there is mail for whoever asks, and changes nothing: a [`Check`] hands it over.
///
/// `{ "operation": "wait-for-mail", "replies_to": "msg-7f3a9c-820" }`
///
/// It is answered once there is some, or with none after [`WAITS_WITHIN`](crate::WAITS_WITHIN), which is sooner than a
/// client gives up. Whoever waits longer asks again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitForMail {
    /// The message of whoever asks to which a reply is waited for. Without it, anything unread is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies_to: Option<MessageId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waited {
    /// Whether it is there.
    pub arrived: bool,
}

impl Operation for WaitForMail {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "wait-for-mail";
    type Answer = Waited;
    type Error = CheckError;
}

/// Why no mail was handed over. That is never the same as there being none.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum CheckError {
    /// Also when somebody else sent it.
    #[error("you sent no message `{message}`")]
    NotSentByYou { message: MessageId },
    #[error("this session is in no workspace, so it has no address and gets no mail")]
    NoAddress,
    #[error("the ID of the request cannot be one: {reason}")]
    NotValid { reason: String },
    #[error("whose mail that is is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    /// It is damaged, and is so the next time too.
    #[error("the mail could not be read: {reason}")]
    NotRead { reason: String },
    /// It may be read the next time.
    #[error("the mail cannot be read now: {reason}")]
    NotReadNow { reason: String },
}

/// `safehouses`: lists the safehouses of an address, the one with the newest message first. It marks nothing.
///
/// `{ "operation": "safehouses", "of": { "typed": "claude@kp/0.19/main" }, "only": ["unread"], "most": 50 }`
///
/// `{ "operation": "safehouses", "of": { "scope": "workspace", "address": "kp/0.19/main" }, "most": 50 }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListSafehouses {
    /// Those of whoever asks without it. Those of another address are for me alone, and so are those with a message that a
    /// scope holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<MessagesOf>,
    /// Those alone for which all of these hold.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub only: BTreeSet<Only>,
    pub most: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Only {
    Unread,
}

impl Operation for ListSafehouses {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "safehouses";
    type Answer = ListedSafehouses;
    type Error = ListError;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedSafehouses {
    /// Whose `unread` these are, in full: mine in the safehouses of a scope.
    pub of: Address,
    pub safehouses: Vec<ListedSafehouse>,
    /// Those among them that the daemon cannot read. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<SafehouseId>,
    /// Whether there are more than were asked for.
    pub more: bool,
    /// As in [`Checked`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_not_known: Option<WorkspaceNotKnown>,
}

/// A safehouse as one address has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedSafehouse {
    pub id: SafehouseId,
    /// In the words of whoever opened it.
    pub subject: MailText,
    pub opened_by: Opener,
    /// Everybody who sent or received a message in it.
    pub with: Vec<Address>,
    pub messages: usize,
    pub unread: usize,
    /// When the newest message was sent, or the newest one that can be read when `last` cannot be.
    pub last_at: Timestamp,
    /// The newest message. Missing for a session, which may have no part in it: `check` hands it its mail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<LastMessage>,
}

/// The newest message of a safehouse, as my own list has it.
///
/// `{ "state": "read", "type": "note", "from": "tom", "written_by": "user", "text": "On main." }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum LastMessage {
    Read {
        #[serde(rename = "type")]
        kind: Kind,
        from: Address,
        written_by: Writer,
        /// The beginning of its body, 200 characters at most, or its subject when it has no body.
        text: MailText,
    },
    /// The daemon cannot read it.
    Unreadable,
    /// Something that a later version says of it.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ListError {
    #[error("this session is in no workspace, so it has no address and no mail")]
    NoAddress,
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
    #[error("the mail of `{address}` is for the user alone")]
    NotYours { address: Address },
    #[error("listing the mail of a scope is for the user alone")]
    ScopeNotYours,
    #[error("the mail could not be read: {reason}")]
    NotRead { reason: String },
}

/// `read`: reads one safehouse, as far as whoever asks took part in it. It marks nothing.
///
/// `{ "operation": "read", "of": "sh-7f3a9c-813" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read {
    pub of: MailReference,
}

impl Operation for Read {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "read";
    type Answer = ReadSafehouse;
    type Error = ReadError;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadSafehouse {
    pub id: SafehouseId,
    /// The oldest first.
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ReadError {
    #[error("this session is in no workspace, so it has no address and no mail")]
    NoAddress,
    #[error("whose mail that is is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    /// Also when whoever asks is not in it, so nobody learns what is there.
    #[error("you have no safehouse and no message `{of}`")]
    NotFound { of: String },
    #[error("the mail could not be read: {reason}")]
    NotRead { reason: String },
}

/// `mark`: marks what I was shown, in my own mailbox alone. It is refused to a session.
///
/// `{ "operation": "mark", "safehouse": "sh-7f3a9c-813", "up_to": 815, "as": "read" }`
///
/// `{ "operation": "mark", "messages": ["msg-7f3a9c-819"], "as": "read" }`
///
/// It says one of the two, whole. It needs no ID of the request: the same one again changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SaidToMark")]
pub struct Mark {
    #[serde(flatten)]
    pub what: ToMark,
    pub r#as: MarkAs,
}

/// What I was shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum ToMark {
    Safehouse {
        safehouse: SafehouseId,
        /// The position of the last message of it, as `messages` says it. What came after it stays as it is.
        up_to: u64,
    },
    /// These alone, whatever else is unread in their safehouses.
    Messages { messages: Vec<MessageId> },
}

/// Each part that a [`Mark`] can say, so that one with parts of both forms is told from either.
#[derive(Deserialize)]
struct SaidToMark {
    safehouse: Option<SafehouseId>,
    up_to: Option<u64>,
    messages: Option<Vec<MessageId>>,
    r#as: MarkAs,
}

/// Why a request says nothing that can be marked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what is marked is a `safehouse` with `up_to`, or `messages`, and not some of both")]
pub struct ToMarkError;

impl TryFrom<SaidToMark> for Mark {
    type Error = ToMarkError;

    fn try_from(said: SaidToMark) -> Result<Self, ToMarkError> {
        let what = match (said.safehouse, said.up_to, said.messages) {
            (Some(safehouse), Some(up_to), None) => ToMark::Safehouse { safehouse, up_to },
            (None, None, Some(messages)) => ToMark::Messages { messages },
            _ => return Err(ToMarkError),
        };
        Ok(Self {
            what,
            r#as: said.r#as,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MarkAs {
    Read,
}

impl Operation for Mark {
    type Feature = WalkieTalkie;
    const NAME: &'static str = "mark";
    type Answer = ();
    type Error = MarkError;
}

/// Why nothing is known to be marked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum MarkError {
    #[error("marking mail is for the user alone")]
    NotYours,
    #[error("whose mail that is is not known now: {reason}")]
    AddressesNotKnown { reason: String },
    /// The mailbox is damaged, and is so the next time too.
    #[error("the mailbox could not be read: {reason}")]
    NotRead { reason: String },
    /// It may be marked the next time.
    #[error("it could not be marked now: {reason}")]
    NotMarked { reason: String },
}

fn not_known(address: &str, nearest: &[Address]) -> String {
    let nearest = listed(". There is: ", nearest);
    format!("mail cannot be sent to `{address}`{nearest}")
}

pub(crate) fn several(address: &str, matches: &[Address]) -> String {
    format!("`{address}` can mean several{}", listed(": ", matches))
}

pub(crate) fn gone(workspace: &WorkspaceAddress, how: Ended) -> String {
    let how = match how {
        Ended::Archived => "archived",
        Ended::Removed => "removed",
    };
    format!("the workspace `{workspace}` was {how}, so nobody reads mail there")
}

pub(crate) fn listed(before: &str, addresses: &[Address]) -> String {
    if addresses.is_empty() {
        return String::new();
    }
    let each: Vec<_> = addresses.iter().map(|it| format!("`{it}`")).collect();
    format!("{before}{}", each.join(", "))
}
