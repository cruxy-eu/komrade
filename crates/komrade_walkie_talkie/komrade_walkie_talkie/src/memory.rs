//! The mail of a daemon in memory, for tests and for `komrade-dev`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use komrade_kernel::{Address, MessageId, SafehouseId};

use crate::contracts::{
    Among, KeptSafehouse, ListFilter, MailBook, MailChanges, MailStore, MailStoreError,
};
use crate::mailbox::Mailbox;
use crate::message::{Message, Safehouse};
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
    mailboxes: BTreeMap<Address, Mailbox>,
    saves: Saves,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Saves {
    #[default]
    Kept,
    Failing,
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

    fn mail(&self) -> MutexGuard<'_, Mail> {
        self.mail.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Mail {
    fn safehouse(&self, id: &SafehouseId) -> Vec<&Message> {
        let messages = self.messages.iter();
        messages.filter(|it| it.safehouse == *id).collect()
    }
}

impl MailStore for MemoryMailStore {
    async fn book(&self) -> Result<Option<MailBook>, MailStoreError> {
        Ok(self.mail().book.clone())
    }

    async fn message(&self, id: &MessageId) -> Result<Option<Message>, MailStoreError> {
        let mail = self.mail();
        Ok(mail.messages.iter().find(|it| it.id == *id).cloned())
    }

    async fn safehouse(&self, id: &SafehouseId) -> Result<Option<Safehouse>, MailStoreError> {
        let messages: Vec<_> = self.mail().safehouse(id).into_iter().cloned().collect();
        if messages.is_empty() {
            return Ok(None);
        }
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
        from: &Address,
        request: &RequestId,
    ) -> Result<Option<Message>, MailStoreError> {
        let mail = self.mail();
        let mut messages = mail.messages.iter();
        let sent = messages.find(|it| it.from == *from && it.request == *request);
        Ok(sent.cloned())
    }

    async fn mailbox(&self, address: &Address) -> Result<Mailbox, MailStoreError> {
        let kept = self.mail().mailboxes.get(address).cloned();
        Ok(kept.unwrap_or_else(|| Mailbox::empty(address.clone())))
    }

    async fn list(&self, filter: &ListFilter) -> Result<Vec<KeptSafehouse>, MailStoreError> {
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
            .filter(|(_, messages)| messages.iter().any(|it| it.concerns(&filter.of)))
            .map(|(newest, messages)| KeptSafehouse {
                id: newest.safehouse.clone(),
                subject: messages[0].subject.clone(),
                with: messages
                    .iter()
                    .flat_map(|it| [it.from.clone(), it.to.clone()])
                    .collect(),
                messages: messages.len(),
                last_at: newest.sent_at,
            });
        Ok(listed.take(filter.most).collect())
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
            let address = mailbox.address().clone();
            mail.mailboxes.insert(address, mailbox.clone());
        }
        Ok(())
    }
}
