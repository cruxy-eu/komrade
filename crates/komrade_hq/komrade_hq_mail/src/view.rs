//! What the window shows of the mail, as plain values. A moment is written by the window, which knows the zone.

use std::sync::Arc;

use komrade_hq_shell::{Attention, Timestamp};
use komrade_kernel::{Address, MessageId, SafehouseId, WorkspaceAddress};
use komrade_walkie_talkie_api::{KeptMessage, LastMessage, MailText, Opener};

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
    /// What I am called, once the daemon said it.
    pub me: Option<Address>,
    /// Missing while no mail is in sight.
    pub list: Option<ListView>,
    /// The selected safehouse of that list.
    pub open: Option<OpenView>,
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
    /// Those of them that wait for me, the oldest first.
    pub waits: Vec<MessageId>,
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
