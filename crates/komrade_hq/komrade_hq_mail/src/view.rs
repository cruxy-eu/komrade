//! What the window shows of the mail, as plain values. A moment is written by the window, which knows the zone.

use std::collections::BTreeSet;
use std::sync::Arc;

use komrade_hq_replies::Draft;
use komrade_hq_shell::{Attention, Timestamp};
use komrade_kernel::{Address, MessageId, SafehouseId, WorkspaceAddress};
use komrade_walkie_talkie_api::{KeptMessage, Kind, LastMessage, MailText, Opener};

use crate::answering::Brings;
use crate::list::Filter;
use crate::names::Names;

/// Where mail is in sight.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shown {
    /// The place, which has my own mail.
    Place,
    /// The tab of a workspace, which has the mail of its sessions, also what I have no part in.
    Workspace(WorkspaceAddress),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailView {
    /// What I am called, once the daemon said it.
    pub me: Option<Address>,
    /// Missing while no mail is in sight.
    pub list: Option<ListView>,
    /// The selected safehouse of that list.
    pub open: Option<OpenView>,
}

impl MailView {
    /// The reply whose field has the keys. While there is none, a field of the mail that has them is the one of the search.
    pub fn writes(&self) -> Option<&ReplyView> {
        let field = self.open.as_ref()?.field.as_ref();
        field.filter(|it| it.is_at == ReplyAt::Field)
    }
}

/// What I can send to a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyView {
    pub message: MessageId,
    /// Who wrote the message.
    pub to: Address,
    pub is: ReplyIs,
    pub draft: Draft,
    pub is_at: ReplyAt,
}

/// What something that I send to a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyIs {
    /// The answer to a question that waits for me, whose options I can choose from, or to an escalation to me that nobody
    /// answered.
    Answer,
    /// It may answer a question or an escalation, and close it: one that is not to me, or a question that my mailbox does not
    /// know yet. Whether that is open is not known.
    MayAnswer,
    /// A reply to a question to me that does not wait any more.
    After(Over),
    Reply,
}

/// Why a question to me does not wait any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// An answer to it is among the messages.
    Answered,
    /// It is not said why. Whoever asked may be gone.
    WaitsNoMore,
}

/// Whether the keys are for a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyAt {
    /// They choose an option of it, and send it.
    Options,
    /// They write in its field.
    Field,
    Elsewhere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListView {
    pub shown: Shown,
    pub filters: [FilterView; 3],
    /// What the search field holds, while there is one.
    pub search: Option<String>,
    pub rows: Vec<RowView>,
    /// Why there is no row.
    pub empty: Option<Empty>,
    /// The safehouses that the daemon cannot read, which no filter hides.
    pub unreadable: Vec<SafehouseId>,
    pub older: Older,
    /// Why the list may not be current.
    pub trouble: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterView {
    pub filter: Filter,
    /// How many safehouses it has, whatever the search.
    pub count: usize,
    pub is_on: bool,
}

/// Whether a list says that the daemon has older safehouses, which only one with a row for each that is known does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Older {
    None,
    NotListed,
    NotKnown,
}

/// Why a list has no row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Empty {
    /// The daemon said nothing yet.
    NotRead,
    NoMail,
    /// Nothing is unread, and nothing waits for me.
    NothingUnread,
    NothingWaits,
    /// The search finds none.
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub id: SafehouseId,
    /// In the words of whoever opened it, who is said with it.
    pub subject: MailText,
    pub opened_by: Opener,
    pub with: Vec<Address>,
    /// How many messages to me I did not read.
    pub unread: usize,
    /// Whether a message in it waits for me.
    pub waits: bool,
    pub last_at: Timestamp,
    pub last: Option<LastMessage>,
    /// The oldest question or other message in it that waits for me, which stands in the place of the last message where the
    /// list is about that.
    pub asks: Option<AsksView>,
    pub is_selected: bool,
}

/// Something that waits for me.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsksView {
    pub kind: Kind,
    /// Its subject, or what it says when it has none.
    pub subject: MailText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenView {
    pub id: SafehouseId,
    /// Another number each time that a safehouse is opened anew, also the same one. Missing until it is opened.
    pub opened: Option<u64>,
    /// In the words of whoever opened it, who is said with it.
    pub subject: MailText,
    pub opened_by: Opener,
    pub with: Vec<Address>,
    /// The oldest first. It is the same value for as long as none came.
    pub messages: Arc<Vec<KeptMessage>>,
    /// Where they are scrolled to as they come in sight. Missing until all of them are there, and the same from then on.
    pub opens_at: Option<OpensAt>,
    /// Where they went on to since: the place of the first of those that came while I was at the end. That one is at the
    /// top, or the last one at the bottom when they fit. It is another place each time that they do.
    pub goes_on_at: Option<usize>,
    /// Those of them that wait for me, the oldest first.
    pub waits: Vec<MessageId>,
    /// Those of them that waited for me at some time since the safehouse was opened, which keep their box.
    pub waited: BTreeSet<MessageId>,
    /// The questions to me among them that do not wait any more, and why.
    pub over: Vec<(MessageId, Over)>,
    /// The message that a key asked for, which comes on the screen whole each time that this is another value.
    pub brings: Option<Brings>,
    /// What those who take part are called.
    pub names: Names,
    /// What I can send to some of them: to each question that waits for me, and where I began something.
    pub replies: Vec<ReplyView>,
    /// The reply that the field under the messages is for: the one that I am at, also while its message is on its way again,
    /// or else the one that I would go to with the key. Missing when there is no message to go to by itself.
    pub field: Option<ReplyView>,
    /// The message of that reply, when it is marked: I am at it, or it is one of several that wait for me.
    pub marked: Option<MessageId>,
    pub contact: Contact,
    /// Behind another window nothing is read, so what the view said to be on the screen is said again in front.
    pub window: Attention,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpensAt {
    /// The first one that I did not read is at the top: the one at this place among the messages.
    Unread(usize),
    /// I read every one, and the last is in sight.
    End,
}

/// How the messages of a safehouse stand. Each safehouse has its own, whatever becomes of the stream of my mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Contact {
    /// None came yet.
    Connecting,
    Live,
    /// Those that are there are all that is known until the daemon is heard again.
    Lost {
        reason: String,
    },
}
