//! What the window shows of the mail, as plain values. A moment is written by the window, which knows the zone.

use std::sync::Arc;

use crate::replies::Draft;
use komrade_hq_shell::{Attention, Names, Timestamp};
use komrade_kernel::{Address, MessageId, SafehouseId, WorkspaceAddress};
use komrade_walkie_talkie_api::{KeptMessage, LastMessage, MailText, Opener};

use crate::answering::Brings;
use crate::list::Filter;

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
    pub draft: Draft,
    pub is_at: ReplyAt,
}

/// Whether the keys are for a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyAt {
    /// They write in its field.
    Field,
    Elsewhere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListView {
    pub shown: Shown,
    pub filters: [FilterView; 2],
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
    NothingUnread,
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
    pub last_at: Timestamp,
    pub last: Option<LastMessage>,
    pub is_selected: bool,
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
    /// The message that a key asked for, which comes on the screen whole each time that this is another value.
    pub brings: Option<Brings>,
    /// What those who take part are called.
    pub names: Names,
    /// What I can send to some of them: where I began something.
    pub replies: Vec<ReplyView>,
    /// The reply that the field under the messages is for: the one that I am at, also while its message is on its way again,
    /// or else the one that I would go to with the key. Missing when there is no message to go to by itself.
    pub field: Option<ReplyView>,
    pub writing: Writing,
    /// The message of that reply while I am at it.
    pub marked: Option<MessageId>,
    pub contact: Contact,
    /// Behind another window nothing is read, so what the view said to be on the screen is said again in front.
    pub window: Attention,
}

/// Whether I can write in a safehouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writing {
    Open,
    /// I have no part in it, and a reply of mine would give me one.
    ReadOnly,
    /// My mailbox is not known, so neither is whether I have a part in it. What I began goes on, and nothing new begins.
    NotKnown,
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
