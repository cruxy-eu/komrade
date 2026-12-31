//! The mail of a daemon in memory, for tests and for `komrade-dev`.

use std::collections::{BTreeMap, BTreeSet};
use std::future::poll_fn;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

use komrade_kernel::{Address, MessageId, RequestId, SafehouseId};

use crate::contracts::{
    InList, KeptAt, KeptReplies, KeptReply, KeptSafehouse, LastMessage, LastOf, ListFilter, ListOf,
    MailBook, MailChanges, MailOf, MailStore, MailStoreError, Origin, ScopePage, Since,
};
use crate::mailbox::Mailbox;
use crate::message::{
    Envelope, Holder, Message, MessageSummary, OpenToReply, Reader, Safehouse, Writer,
};
use crate::scope::{Filed, Scope};

/// A [`MailStore`] that forgets everything when its last clone is dropped. A clone is the same store.
#[derive(Debug, Clone, Default)]
pub struct MemoryMailStore {
    mail: Arc<Mutex<Mail>>,
}

#[derive(Debug, Default)]
struct Mail {
    book: Option<MailBook>,
    messages: Vec<Message>,
    mailboxes: BTreeMap<Holder, Mailbox>,
    unreadable: BTreeMap<MessageId, Damage>,
    unreadable_mailboxes: BTreeSet<Holder>,
    saves: Saves,
    mailboxes_read: MailboxesRead,
    disk: Disk,
}

/// What of a message is nothing that this build reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Damage {
    Whole,
    Body,
    /// What its sender was called.
    Sender,
    /// Who its sender was.
    Writer,
}

#[derive(Debug, Default)]
enum Disk {
    #[default]
    Moves,
    /// With who waits for it.
    StandsStill(Vec<Waker>),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Saves {
    #[default]
    Kept,
    Failing,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum MailboxesRead {
    #[default]
    Whole,
    NotNow,
}

impl MemoryMailStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fails each save from now on.
    pub fn fail_saves(&self) {
        self.mail().saves = Saves::Failing;
    }

    /// Keeps what is saved again.
    pub fn keep_saves(&self) {
        self.mail().saves = Saves::Kept;
    }

    /// Fails each read of a mailbox from now on.
    pub fn fail_mailboxes(&self) {
        self.mail().mailboxes_read = MailboxesRead::NotNow;
    }

    /// Reads mailboxes again.
    pub fn read_mailboxes(&self) {
        self.mail().mailboxes_read = MailboxesRead::Whole;
    }

    /// Has whoever reads or saves wait from now on.
    pub fn stand_still(&self) {
        self.mail().disk = Disk::StandsStill(Vec::new());
    }

    /// Reads and saves again, also for those who wait.
    pub fn go_on(&self) {
        if let Disk::StandsStill(waiting) = std::mem::take(&mut self.mail().disk) {
            waiting.into_iter().for_each(Waker::wake);
        }
    }

    /// Whether somebody waits because it [stands still](Self::stand_still).
    pub fn is_waited_for(&self) -> bool {
        matches!(&self.mail().disk, Disk::StandsStill(waiting) if !waiting.is_empty())
    }

    async fn moves(&self) {
        poll_fn(|context| match &mut self.mail().disk {
            Disk::Moves => Poll::Ready(()),
            Disk::StandsStill(waiting) => {
                waiting.push(context.waker().clone());
                Poll::Pending
            }
        })
        .await;
    }

    /// Has `message` be nothing that this build reads from now on.
    pub fn make_unreadable(&self, message: MessageId) {
        self.mail().unreadable.insert(message, Damage::Whole);
    }

    /// Has the body alone of `message` be nothing that this build reads from now on.
    pub fn make_body_unreadable(&self, message: MessageId) {
        self.mail().unreadable.insert(message, Damage::Body);
    }

    /// Has what the sender of `message` was called be nothing that this build reads from now on.
    pub fn make_sender_unreadable(&self, message: MessageId) {
        self.mail().unreadable.insert(message, Damage::Sender);
    }

    /// Has who sent `message` be nothing that this build reads from now on.
    pub fn make_writer_unreadable(&self, message: MessageId) {
        self.mail().unreadable.insert(message, Damage::Writer);
    }

    /// Has the mailbox of `holder` be nothing that this build reads from now on.
    pub fn make_mailbox_unreadable(&self, holder: Holder) {
        self.mail().unreadable_mailboxes.insert(holder);
    }

    fn mail(&self) -> MutexGuard<'_, Mail> {
        self.mail.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn unreadable(message: &Message) -> MailStoreError {
    MailStoreError::Unreadable {
        what: format!("the message `{}`", message.id),
        reason: "a test made it so".to_owned(),
    }
}

fn is_listed(message: &Message, of: &ListOf) -> bool {
    match of {
        ListOf::Mail(of) => is_of(message, of),
        ListOf::Scope(scope) => scope.holds(&Filed::from(message)),
    }
}

fn is_of(message: &Message, of: &MailOf) -> bool {
    match of {
        MailOf::Holders(holders) => holders.iter().any(|it| message.concerns(it)),
        MailOf::Address { address, now } => {
            message.from == *address
                || message.to == *address
                || now.as_ref().is_some_and(|holder| message.concerns(holder))
        }
    }
}

impl Mail {
    fn safehouse(&self, id: &SafehouseId) -> Vec<&Message> {
        let messages = self.messages.iter();
        messages.filter(|it| it.safehouse == *id).collect()
    }

    fn read(&self, message: &Message) -> Result<Message, MailStoreError> {
        match self.unreadable.get(&message.id) {
            Some(Damage::Whole | Damage::Body | Damage::Sender | Damage::Writer) => {
                Err(unreadable(message))
            }
            None => Ok(message.clone()),
        }
    }

    /// Who sent `message`, when that can be read.
    fn writer(&self, message: &Message) -> Option<Writer> {
        match self.unreadable.get(&message.id) {
            Some(Damage::Writer) => None,
            Some(Damage::Whole | Damage::Body | Damage::Sender) | None => Some(message.by.clone()),
        }
    }

    /// Who sent and received `message`, as far as that can be read.
    fn ends(&self, message: &Message) -> Vec<Holder> {
        let by = self.writer(message);
        let ends = by.iter().map(Holder::from);
        ends.chain([message.holder.clone()]).collect()
    }

    fn envelope(&self, message: &Message) -> Result<Envelope, MailStoreError> {
        match self.unreadable.get(&message.id) {
            Some(Damage::Sender | Damage::Writer) => Err(unreadable(message)),
            Some(Damage::Whole | Damage::Body) | None => Ok(Envelope::from(message)),
        }
    }

    /// `message` as a reply to `asked`, when it may be one.
    fn reply_to(&self, asked: &MessageId, message: &Message) -> Option<KeptReply> {
        let unreadable = KeptReply::Unreadable {
            id: message.id.clone(),
            by: self.writer(message),
            holder: Some(message.holder.clone()),
        };
        if let Some(Damage::Whole) = self.unreadable.get(&message.id) {
            return Some(unreadable);
        }
        let is_reply = message.replied_to().is_some_and(|it| it.message == *asked);
        is_reply.then(|| match self.writer(message) {
            Some(by) => KeptReply::Reply {
                id: message.id.clone(),
                by,
            },
            None => unreadable,
        })
    }
}

impl MailStore for MemoryMailStore {
    async fn book(&self) -> Result<Option<MailBook>, MailStoreError> {
        self.moves().await;
        Ok(self.mail().book.clone())
    }

    async fn message(&self, id: &MessageId) -> Result<Option<Message>, MailStoreError> {
        self.moves().await;
        let mail = self.mail();
        let message = mail.messages.iter().find(|it| it.id == *id);
        message.map(|it| mail.read(it)).transpose()
    }

    async fn safehouse_of(
        &self,
        id: &MessageId,
        reader: &Reader,
    ) -> Result<Option<SafehouseId>, MailStoreError> {
        self.moves().await;
        let mail = self.mail();
        let message = mail.messages.iter().find(|it| it.id == *id);
        let seen = message.filter(|it| reader.sees_mail_of(&mail.ends(it)));
        Ok(seen.map(|it| it.safehouse.clone()))
    }

    async fn open_to_reply(
        &self,
        id: &MessageId,
        reader: &Reader,
    ) -> Result<Option<OpenToReply>, MailStoreError> {
        self.moves().await;
        let mail = self.mail();
        let message = mail.messages.iter().find(|it| it.id == *id);
        let seen = message.filter(|it| reader.sees_mail_of(&mail.ends(it)));
        let Some(message) = seen else {
            return Ok(None);
        };
        let others = mail.safehouse(&message.safehouse).into_iter();
        let others = others.filter(|it| it.id != *id).map(|it| mail.ends(it));
        let envelope = mail.envelope(message)?;
        Ok(Some(OpenToReply::new(envelope, others)))
    }

    async fn safehouse(
        &self,
        id: &SafehouseId,
        reader: &Reader,
    ) -> Result<Option<Safehouse>, MailStoreError> {
        self.moves().await;
        let messages = {
            let mail = self.mail();
            let messages = mail.safehouse(id);
            if !(messages.iter()).any(|it| reader.sees_mail_of(&mail.ends(it))) {
                return Ok(None);
            }
            let messages = messages.into_iter().map(|it| mail.read(it));
            messages.collect::<Result<Vec<_>, _>>()?
        };
        let safehouse = Safehouse::new(messages);
        safehouse
            .map(Some)
            .map_err(|error| MailStoreError::Unreadable {
                what: format!("the safehouse `{id}`"),
                reason: error.to_string(),
            })
    }

    async fn sent_with(
        &self,
        by: &Writer,
        request: &RequestId,
    ) -> Result<Option<Message>, MailStoreError> {
        self.moves().await;
        let mail = self.mail();
        let mut messages = mail.messages.iter();
        let sent =
            messages.find(|it| mail.writer(it).as_ref() == Some(by) && it.request == *request);
        sent.map(|it| mail.read(it)).transpose()
    }

    async fn replies_to(&self, id: &MessageId) -> Result<Option<KeptReplies>, MailStoreError> {
        self.moves().await;
        let mail = self.mail();
        let Some(message) = mail.messages.iter().find(|it| it.id == *id) else {
            return Ok(None);
        };
        let origin = match mail.envelope(message) {
            Ok(envelope) => Origin::Read { by: envelope.by },
            Err(error) => Origin::Unreadable {
                by: mail.writer(message),
                holders: (mail.safehouse(&message.safehouse).iter())
                    .flat_map(|it| mail.ends(it))
                    .collect(),
                reason: error.to_string(),
            },
        };
        let later = mail.safehouse(&message.safehouse).into_iter();
        let later = later.skip_while(|it| it.id != *id).skip(1);
        let replies = later.filter_map(|it| mail.reply_to(id, it));
        Ok(Some(KeptReplies {
            origin,
            replies: replies.collect(),
        }))
    }

    async fn mailbox(&self, holder: &Holder) -> Result<Mailbox, MailStoreError> {
        self.moves().await;
        if self.mail().mailboxes_read == MailboxesRead::NotNow {
            return Err(MailStoreError::Unavailable {
                reason: "the disk is gone".to_owned(),
            });
        }
        if self.mail().unreadable_mailboxes.contains(holder) {
            return Err(MailStoreError::Unreadable {
                what: format!("the mailbox of {holder}"),
                reason: "a test made it so".to_owned(),
            });
        }
        let kept = self.mail().mailboxes.get(holder).cloned();
        Ok(kept.unwrap_or_else(|| Mailbox::empty(holder.clone())))
    }

    async fn holders_at(&self, address: &Address) -> Result<BTreeSet<Holder>, MailStoreError> {
        self.moves().await;
        let mail = self.mail();
        let mut holders = BTreeSet::new();
        for message in &mail.messages {
            let sent = (message.from == *address).then(|| Holder::from(&message.by));
            let received = (message.to == *address).then(|| message.holder.clone());
            holders.extend(sent.into_iter().chain(received));
        }
        Ok(holders)
    }

    async fn list(&self, filter: &ListFilter) -> Result<Vec<InList>, MailStoreError> {
        self.moves().await;
        let mail = self.mail();
        let mut seen = BTreeSet::new();
        let newest_first = mail.messages.iter().rev();
        let listed = newest_first
            .filter(|it| seen.insert(&it.safehouse))
            .filter(|it| filter.among.holds(&it.safehouse))
            .map(|newest| (newest, mail.safehouse(&newest.safehouse)))
            .filter(|(_, messages)| messages.iter().any(|it| is_listed(it, &filter.of)))
            .map(|(newest, messages)| {
                let id = newest.safehouse.clone();
                let first = messages[0];
                let is_damaged = |it: &Message| mail.unreadable.contains_key(&it.id);
                let subject = first.subject.clone().filter(|_| !is_damaged(first));
                let Some(subject) = subject else {
                    return InList::Unreadable { id };
                };
                let last = match filter.last {
                    LastOf::LeftOut if is_damaged(newest) => return InList::Unreadable { id },
                    LastOf::LeftOut => None,
                    LastOf::Beginning { .. } if is_damaged(newest) => Some(LastMessage::Unreadable),
                    LastOf::Beginning { characters } => Some(LastMessage::Read {
                        summary: Box::new(MessageSummary::from(newest)),
                        beginning: newest.body.beginning(characters),
                    }),
                };
                let newest_read = messages.iter().rev().find(|it| !is_damaged(it));
                InList::Safehouse(Box::new(KeptSafehouse {
                    id,
                    subject,
                    opened_by: first.by.clone(),
                    opened_from: first.from.clone(),
                    with: messages
                        .iter()
                        .flat_map(|it| [it.from.clone(), it.to.clone()])
                        .collect(),
                    messages: messages.len(),
                    last_at: newest_read.unwrap_or(&first).sent_at,
                    last,
                }))
            });
        Ok(listed.take(filter.most).collect())
    }

    async fn page(
        &self,
        scope: &Scope,
        since: Since,
        most: usize,
    ) -> Result<ScopePage, MailStoreError> {
        self.moves().await;
        let mail = self.mail();
        let held = mail.messages.iter();
        let held: Vec<_> = held.filter(|it| scope.holds(&Filed::from(*it))).collect();
        let position = |message: &Message| message.id.number().get();
        let after = match since {
            Since::After(after) => after,
            Since::Last(count) => match held.len().checked_sub(count.saturating_add(1)) {
                Some(before) => position(held[before]),
                None => 0,
            },
        };
        let following: Vec<_> = held.iter().filter(|it| position(it) > after).collect();
        let messages = following.iter().take(most).map(|it| KeptAt {
            position: position(it),
            message: mail.read(it).ok(),
        });
        Ok(ScopePage {
            after,
            messages: messages.collect(),
            left: following.len().saturating_sub(most),
            newest: held.last().map(|it| position(it)),
        })
    }

    async fn save(&self, changes: &MailChanges) -> Result<(), MailStoreError> {
        self.moves().await;
        let mut mail = self.mail();
        let failed = |reason: &str| MailStoreError::Unavailable {
            reason: reason.to_owned(),
        };
        if mail.saves == Saves::Failing {
            return Err(failed("the disk is full"));
        }
        if let Some(sent) = &changes.sent {
            if (mail.book.as_ref()).is_some_and(|kept| kept.last >= sent.book.last) {
                return Err(failed("the number of the message was used before"));
            }
            mail.book = Some(sent.book.clone());
            mail.messages.push(sent.message.clone());
        }
        for mailbox in &changes.mailboxes {
            let holder = mailbox.holder().clone();
            mail.mailboxes.insert(holder, mailbox.clone());
        }
        Ok(())
    }
}
