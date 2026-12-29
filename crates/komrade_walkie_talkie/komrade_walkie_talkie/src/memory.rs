//! The mail of a daemon in memory, for tests and for `komrade-dev`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use komrade_kernel::{Address, MessageId, SafehouseId};

use crate::contracts::{
    Among, InList, KeptAt, KeptSafehouse, LastMessage, LastOf, ListFilter, ListOf, MailBook,
    MailChanges, MailOf, MailStore, MailStoreError, ScopePage, Since,
};
use crate::mailbox::Mailbox;
use crate::message::{Holder, Message, MessageSummary, Reader, Safehouse, Writer};
use crate::scope::{Filed, Scope};
use crate::text::RequestId;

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
    unreadable: BTreeSet<MessageId>,
    unreadable_mailboxes: BTreeSet<Holder>,
    saves: Saves,
    mailboxes_read: MailboxesRead,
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

    /// Has `message` be nothing that this build reads from now on.
    pub fn make_unreadable(&self, message: MessageId) {
        self.mail().unreadable.insert(message);
    }

    /// Has the mailbox of `holder` be nothing that this build reads from now on.
    pub fn make_mailbox_unreadable(&self, holder: Holder) {
        self.mail().unreadable_mailboxes.insert(holder);
    }

    fn mail(&self) -> MutexGuard<'_, Mail> {
        self.mail.lock().unwrap_or_else(PoisonError::into_inner)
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
        if self.unreadable.contains(&message.id) {
            return Err(MailStoreError::Unreadable {
                what: format!("the message `{}`", message.id),
                reason: "a test made it so".to_owned(),
            });
        }
        Ok(message.clone())
    }
}

impl MailStore for MemoryMailStore {
    async fn book(&self) -> Result<Option<MailBook>, MailStoreError> {
        Ok(self.mail().book.clone())
    }

    async fn message(&self, id: &MessageId) -> Result<Option<Message>, MailStoreError> {
        let mail = self.mail();
        let message = mail.messages.iter().find(|it| it.id == *id);
        message.map(|it| mail.read(it)).transpose()
    }

    async fn summary(&self, id: &MessageId) -> Result<Option<MessageSummary>, MailStoreError> {
        let message = self.message(id).await?;
        Ok(message.as_ref().map(MessageSummary::from))
    }

    async fn safehouse_of(
        &self,
        id: &MessageId,
        reader: &Reader,
    ) -> Result<Option<SafehouseId>, MailStoreError> {
        let mail = self.mail();
        let message = mail.messages.iter().find(|it| it.id == *id);
        let seen = message.filter(|it| reader.sees(it));
        Ok(seen.map(|it| it.safehouse.clone()))
    }

    async fn safehouse(
        &self,
        id: &SafehouseId,
        reader: &Reader,
    ) -> Result<Option<Safehouse>, MailStoreError> {
        let messages = {
            let mail = self.mail();
            let messages = mail.safehouse(id);
            if !messages.iter().any(|it| reader.sees(it)) {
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
        let mail = self.mail();
        let mut messages = mail.messages.iter();
        let sent = messages.find(|it| it.by == *by && it.request == *request);
        sent.map(|it| mail.read(it)).transpose()
    }

    async fn mailbox(&self, holder: &Holder) -> Result<Mailbox, MailStoreError> {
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
        let mail = self.mail();
        let mut seen = BTreeSet::new();
        let newest_first = mail.messages.iter().rev();
        let listed = newest_first
            .filter(|it| seen.insert(&it.safehouse))
            .filter(|it| match &filter.among {
                Among::All => true,
                Among::Only(ids) => ids.contains(&it.safehouse),
            })
            .map(|newest| (newest, mail.safehouse(&newest.safehouse)))
            .filter(|(_, messages)| messages.iter().any(|it| is_listed(it, &filter.of)))
            .map(|(newest, messages)| {
                let id = newest.safehouse.clone();
                let first = messages[0];
                let is_damaged = |it: &Message| mail.unreadable.contains(&it.id);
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
