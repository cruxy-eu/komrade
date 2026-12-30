//! What of the mail of one holder is unread.

use std::collections::{BTreeSet, VecDeque};

use komrade_kernel::{Address, MessageId, RequestId, SafehouseId};

use crate::message::{Holder, Writer};

/// Whether a message is worth a turn of an agent that does nothing now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wakes {
    AnIdleAgent,
    /// It waits for the next turn, whoever begins that.
    Nobody,
}

/// A message in a mailbox, which its recipient did not read yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub message: MessageId,
    pub safehouse: SafehouseId,
    /// What whoever wrote it was called then.
    pub from: Address,
    pub by: Writer,
    pub wakes: Wakes,
    /// Where it stands among all that this daemon kept.
    pub position: u64,
}

impl Entry {
    /// Whether there is anything in it for `reader`: they did not write it themselves.
    pub(crate) fn is_for(&self, reader: &Writer) -> bool {
        self.by != *reader
    }
}

/// The messages that one request was handed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handed {
    pub request: RequestId,
    pub messages: Vec<MessageId>,
}

/// The mailbox of its holder: each message to them that is unread, in the order in which they were kept, and what its last requests were handed.
///
/// A message with no entry was read, so a mailbox that cannot be read is never taken for an empty one.
#[ddd::aggregate]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailbox {
    holder: Holder,
    entries: Vec<Entry>,
    checks: VecDeque<Handed>,
}

/// Why some entries are no [`Mailbox`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MailboxError {
    #[error("`{message}` is not after the one before it")]
    OutOfOrder { message: MessageId },
}

impl Mailbox {
    /// As many requests as a mailbox knows what they were handed.
    pub const KEPT_CHECKS: usize = 8;

    /// The mailbox of `holder` before it received anything.
    pub fn empty(holder: Holder) -> Self {
        Self {
            holder,
            entries: Vec::new(),
            checks: VecDeque::new(),
        }
    }

    /// A mailbox as it was kept. Of `checks`, the oldest first, only the last ones stay.
    pub fn from_parts(
        holder: Holder,
        entries: Vec<Entry>,
        checks: Vec<Handed>,
    ) -> Result<Self, MailboxError> {
        let late = entries
            .windows(2)
            .find(|two| two[0].position >= two[1].position);
        if let Some(two) = late {
            let message = two[1].message.clone();
            return Err(MailboxError::OutOfOrder { message });
        }
        let mut mailbox = Self {
            entries,
            ..Self::empty(holder)
        };
        for handed in checks {
            mailbox.remember(handed);
        }
        Ok(mailbox)
    }

    pub fn holder(&self) -> &Holder {
        &self.holder
    }

    /// What its last requests were handed, the oldest first.
    pub fn checks(&self) -> impl Iterator<Item = &Handed> {
        self.checks.iter()
    }

    /// The oldest first.
    pub fn unread(&self) -> &[Entry] {
        &self.entries
    }

    /// What is unread and is handed to `reader`: nobody is handed what they wrote themselves, which a session may have done
    /// to its workspace before it was the main one there.
    pub fn unread_for<'a>(&'a self, reader: &'a Writer) -> impl Iterator<Item = &'a Entry> {
        self.entries.iter().filter(|it| it.is_for(reader))
    }

    /// What `request` was handed, when it is one of the last.
    pub fn handed_to(&self, request: &RequestId) -> Option<&Handed> {
        self.checks.iter().find(|handed| handed.request == *request)
    }

    /// Takes in a message that was just kept, after every other.
    pub(crate) fn receive(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    /// Marks `messages` read, which were handed over for `request`. Some may be in another mailbox that they read.
    pub(crate) fn hand_over(&mut self, request: RequestId, messages: Vec<MessageId>) {
        self.mark_read(&messages);
        self.remember(Handed { request, messages });
    }

    /// Lets go of those of `messages` that are in this one: they were read.
    pub(crate) fn mark_read(&mut self, messages: &[MessageId]) {
        let handed: BTreeSet<_> = messages.iter().collect();
        self.entries.retain(|it| !handed.contains(&it.message));
    }

    fn remember(&mut self, handed: Handed) {
        self.checks.push_back(handed);
        while self.checks.len() > Self::KEPT_CHECKS {
            self.checks.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(number: u64) -> Entry {
        Entry {
            message: format!("msg-7f3a9c-{number}").parse().unwrap(),
            safehouse: format!("sh-7f3a9c-{number}").parse().unwrap(),
            from: "claude@kp/api".parse().unwrap(),
            by: Writer::Session {
                id: "a1b2c3d4".into(),
            },
            wakes: Wakes::Nobody,
            position: number,
        }
    }

    #[test]
    fn a_message_leaves_once_it_was_read() {
        let entries = vec![entry(1), entry(2), entry(3)];
        let messages: Vec<_> = entries[..2].iter().map(|it| it.message.clone()).collect();
        let mut mailbox = Mailbox::from_parts(Holder::Me, entries, Vec::new()).unwrap();
        let request = RequestId::new("r-00000001").unwrap();

        mailbox.hand_over(request.clone(), messages.clone());

        assert_eq!(mailbox.unread(), [entry(3)]);
        assert_eq!(mailbox.handed_to(&request).unwrap().messages, messages);
    }

    #[test]
    fn only_the_last_requests_are_remembered() {
        let request = |number: usize| RequestId::new(&format!("r-0000000{number}")).unwrap();
        let mut mailbox = Mailbox::empty(Holder::Me);

        for number in 0..9 {
            mailbox.hand_over(request(number), Vec::new());
        }

        assert_eq!(mailbox.handed_to(&request(0)), None);
        assert_eq!(mailbox.checks().count(), 8);
    }

    #[test]
    fn a_mailbox_holds_no_message_out_of_order() {
        let (one, two) = (entry(1), entry(2));
        assert_eq!(
            Mailbox::from_parts(Holder::Me, vec![two, one.clone()], Vec::new()),
            Err(MailboxError::OutOfOrder {
                message: one.message
            })
        );
    }
}
