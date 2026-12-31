//! Where mail is kept.
//!
//! The core calls none of it: it says what to read and to keep in its outputs, and the edge does it.

use std::collections::BTreeSet;
use std::num::NonZeroU64;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MailMark, MessageId, RequestId, SafehouseId};

use crate::mailbox::Mailbox;
use crate::message::{Holder, Message, MessageSummary, OpenToReply, Reader, Safehouse, Writer};
use crate::scope::Scope;
use crate::text::{Body, Subject};

/// What the IDs of the messages of a daemon are made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailBook {
    pub mark: MailMark,
    /// The number of the last message that was kept.
    pub last: NonZeroU64,
}

impl MailBook {
    /// The book once one more message was kept.
    pub fn next(&self) -> Self {
        Self {
            mark: self.mark.clone(),
            last: self.last.saturating_add(1),
        }
    }

    /// The ID of the message with the `number`, whether it is kept or not.
    pub fn id_of(&self, number: NonZeroU64) -> MessageId {
        MessageId::new(self.mark.clone(), number)
    }
}

/// A message to keep, which was kept nowhere before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMessage {
    /// The book with this message, whose number is its place after every other.
    pub book: MailBook,
    pub message: Message,
}

/// What one request changes, which is kept whole or not at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailChanges {
    pub sent: Option<NewMessage>,
    /// Each in place of the one that was kept.
    pub mailboxes: Vec<Mailbox>,
}

/// Whose mail is meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailOf {
    /// What these sent and received, under each address that they had: one of them, and the workspace whose mail they read.
    Holders(Vec<Holder>),
    /// What was sent from an address and to it, whoever had it then, and all that whoever has it `now` holds. It is the
    /// mail of several, so it is for me alone.
    Address {
        address: Address,
        now: Option<Holder>,
    },
}

/// Which safehouses to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListFilter {
    pub of: ListOf,
    pub among: Among,
    pub most: usize,
    pub last: LastOf,
}

/// Which mail a safehouse has to hold to be listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListOf {
    Mail(MailOf),
    /// The mail of others too, so it is for me alone.
    Scope(Scope),
}

/// What a list says of the last message in each safehouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastOf {
    /// Nothing: whoever lists may not see that message, or would read it without its being marked as read.
    LeftOut,
    /// Its beginning, as [`Body::beginning`] counts.
    Beginning { characters: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Among {
    All,
    Only(BTreeSet<SafehouseId>),
    /// Those that whoever asks has already, which are not read again.
    Without(BTreeSet<SafehouseId>),
}

impl Among {
    pub fn holds(&self, id: &SafehouseId) -> bool {
        match self {
            Self::All => true,
            Self::Only(ids) => ids.contains(id),
            Self::Without(ids) => !ids.contains(id),
        }
    }
}

/// A safehouse in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptSafehouse {
    pub id: SafehouseId,
    /// That of its first message.
    pub subject: Subject,
    /// Who wrote that message, and so the subject.
    pub opened_by: Writer,
    /// What they were called then.
    pub opened_from: Address,
    /// Everybody who sent or received a message in it.
    pub with: BTreeSet<Address>,
    pub messages: usize,
    /// When its newest message was sent, or the newest one that can be read when `last` cannot be.
    pub last_at: DateTime<Utc>,
    /// None when it was [left out](LastOf::LeftOut).
    pub last: Option<LastMessage>,
}

/// The last message in a safehouse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LastMessage {
    Read {
        summary: Box<MessageSummary>,
        beginning: Body,
    },
    /// It is there, and is nothing that this build reads. What else a list says of its safehouse holds.
    Unreadable,
}

/// One place in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InList {
    Safehouse(Box<KeptSafehouse>),
    /// It is there, and what a list says of it is nothing that this build reads.
    Unreadable {
        id: SafehouseId,
    },
}

/// From where on the messages of a scope are read. The position of a message is its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    /// After this position, which is 0 for all of them.
    After(u64),
    /// As many of the last ones.
    Last(usize),
}

/// A message where it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptAt {
    pub position: u64,
    /// None when this build cannot read it.
    pub message: Option<Message>,
}

/// The replies to one message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptReplies {
    pub origin: Origin,
    /// The first one first.
    pub replies: Vec<KeptReply>,
}

/// The message that replies go to, as far as it can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Read {
        by: Writer,
    },
    /// It cannot be read who sent or received it, or where.
    Unreadable {
        /// None when that is what cannot be read.
        by: Option<Writer>,
        /// Everybody who sent or received a message of its safehouse, as far as that can be read.
        holders: BTreeSet<Holder>,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptReply {
    Reply {
        id: MessageId,
        by: Writer,
    },
    /// It came later in the same safehouse, and this build cannot read whether it is a reply, or by whom. What can be read of
    /// its writer and its holder is there.
    Unreadable {
        id: MessageId,
        by: Option<Writer>,
        holder: Option<Holder>,
    },
}

/// Messages of a scope that follow one another: none between them is left out, nor between the first one and `after`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopePage {
    pub after: u64,
    /// The oldest first.
    pub messages: Vec<KeptAt>,
    /// How many more come after these.
    pub left: usize,
    /// The position of the newest message in the scope, in the page or not. None when there is none.
    pub newest: Option<u64>,
}

/// Where a daemon keeps its mail. Nothing is ever removed.
pub trait MailStore: Send + Sync {
    /// `None` before the first message.
    fn book(&self) -> impl Future<Output = Result<Option<MailBook>, MailStoreError>> + Send;

    fn message(
        &self,
        id: &MessageId,
    ) -> impl Future<Output = Result<Option<Message>, MailStoreError>> + Send;

    /// The safehouse of the message `id`, when `reader` sees that message. Whose a message is, is known also of one that
    /// cannot be read, so whoever does not see it never learns that it is there.
    fn safehouse_of(
        &self,
        id: &MessageId,
        reader: &Reader,
    ) -> impl Future<Output = Result<Option<SafehouseId>, MailStoreError>> + Send;

    /// The message `id` as whoever replies to it needs it, when `reader` sees that message. It reads no text, so a damaged one
    /// keeps nobody from replying, whether it is that message or another one of its safehouse.
    ///
    /// # Errors
    ///
    /// [`MailStoreError::Unreadable`] when it cannot be read who sent or received it, or where.
    fn open_to_reply(
        &self,
        id: &MessageId,
        reader: &Reader,
    ) -> impl Future<Output = Result<Option<OpenToReply>, MailStoreError>> + Send;

    /// The safehouse with every message in it, when `reader` sees one of them, also one that cannot be read.
    ///
    /// # Errors
    ///
    /// [`MailStoreError::Unreadable`] when a message in it cannot be read.
    fn safehouse(
        &self,
        id: &SafehouseId,
        reader: &Reader,
    ) -> impl Future<Output = Result<Option<Safehouse>, MailStoreError>> + Send;

    /// What `by` sent with `request`, when they did, whatever their address was.
    fn sent_with(
        &self,
        by: &Writer,
        request: &RequestId,
    ) -> impl Future<Output = Result<Option<Message>, MailStoreError>> + Send;

    /// Who sent the message `id`, and what replies to it. `None` when it is not there. It reads no body.
    ///
    /// Damage of that message is no error: it is said in [`Origin`], and who may hear of it is not for a store to say.
    fn replies_to(
        &self,
        id: &MessageId,
    ) -> impl Future<Output = Result<Option<KeptReplies>, MailStoreError>> + Send;

    /// The mailbox of `holder`, an empty one when nothing was kept of it.
    ///
    /// # Errors
    ///
    /// [`MailStoreError::Unreadable`] when what was kept is no mailbox that this build reads: it is never taken for an
    /// empty one, in which every message was read.
    fn mailbox(
        &self,
        holder: &Holder,
    ) -> impl Future<Output = Result<Mailbox, MailStoreError>> + Send;

    /// Everybody who sent or received a message under `address`.
    fn holders_at(
        &self,
        address: &Address,
    ) -> impl Future<Output = Result<BTreeSet<Holder>, MailStoreError>> + Send;

    /// The safehouses that `filter` lets through, the one with the newest message first. It reads no body but that of the
    /// last message, when `filter` asks for its beginning. Without that, a damaged last message is an unreadable safehouse.
    fn list(
        &self,
        filter: &ListFilter,
    ) -> impl Future<Output = Result<Vec<InList>, MailStoreError>> + Send;

    /// At most `most` messages that `scope` holds, from `since` on. One that cannot be read is among them.
    fn page(
        &self,
        scope: &Scope,
        since: Since,
        most: usize,
    ) -> impl Future<Output = Result<ScopePage, MailStoreError>> + Send;

    /// Keeps all of `changes`, or none of it.
    ///
    /// # Errors
    ///
    /// [`MailStoreError`] also when the number of a new message is not after that of every other: a number names one
    /// message.
    fn save(
        &self,
        changes: &MailChanges,
    ) -> impl Future<Output = Result<(), MailStoreError>> + Send;
}

/// Why mail was not read or kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MailStoreError {
    #[error("the mail could not be read or written where it is kept: {reason}")]
    Unavailable { reason: String },
    /// One thing that is kept is nothing that this build reads. The others are not held up by it.
    #[error("{what} cannot be read: {reason}")]
    Unreadable { what: String, reason: String },
}

/// Every store of the Walkie Talkie, as one trait: what it keeps in a daemon's archive.
pub trait MailStores: Send + Sync {
    type MailStore: MailStore;

    fn mail(&self) -> &Self::MailStore;
}
