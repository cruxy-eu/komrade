//! What is left to do with the mail of one holder.

use std::collections::{BTreeSet, VecDeque};

use komrade_kernel::{Address, MessageId, SafehouseId};

use crate::message::{Holder, Writer};
use crate::text::RequestId;

/// Whether the recipient was handed a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    Unread,
    /// By whom it was read: several sessions read the mail of a workspace, one after the other.
    Read {
        by: Writer,
    },
}

/// What a message wants of its recipient but to be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wants {
    Nothing,
    /// No more than to be read. It says that its writer went on without an answer, and is told apart so that what went on
    /// without me is found without reading each unread message.
    ToBeKnown,
    /// It is an escalation, which waits until it is read or answered.
    Action,
    /// It is a question that nobody answered.
    AnAnswer,
}

/// A message in a mailbox, while something is left to do with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub message: MessageId,
    pub safehouse: SafehouseId,
    /// What whoever wrote it was called then.
    pub from: Address,
    pub by: Writer,
    /// Where it stands among all that this daemon kept.
    pub position: u64,
    pub read: Read,
    pub wants: Wants,
}

impl Entry {
    /// Whether it is in a mailbox at all: a message that was read and wants no answer is not.
    fn is_left(&self) -> bool {
        self.read == Read::Unread || self.wants == Wants::AnAnswer
    }

    /// Whether there is anything in it for `reader`: they did not write it themselves.
    pub(crate) fn is_for(&self, reader: &Writer) -> bool {
        self.by != *reader
    }

    /// Whether somebody waits for its recipient to do something.
    pub fn waits(&self) -> bool {
        match self.wants {
            Wants::Nothing | Wants::ToBeKnown => false,
            Wants::Action => self.read == Read::Unread,
            Wants::AnAnswer => true,
        }
    }
}

/// The messages that one request was handed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handed {
    pub request: RequestId,
    pub messages: Vec<MessageId>,
}

/// The mailbox of its holder: each message to them that is unread or that waits for an answer, in the order in which
/// they were kept, and what its last requests were handed.
///
/// A message with no entry was read, so a mailbox that cannot be read is never taken for an empty one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailbox {
    holder: Holder,
    entries: Vec<Entry>,
    checks: VecDeque<Handed>,
}

/// Why some entries are no [`Mailbox`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MailboxError {
    #[error("nothing is left to do with `{message}`")]
    Done { message: MessageId },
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
    pub fn kept(
        holder: Holder,
        entries: Vec<Entry>,
        checks: Vec<Handed>,
    ) -> Result<Self, MailboxError> {
        if let Some(done) = entries.iter().find(|entry| !entry.is_left()) {
            let message = done.message.clone();
            return Err(MailboxError::Done { message });
        }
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

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// What its last requests were handed, the oldest first.
    pub fn checks(&self) -> impl Iterator<Item = &Handed> {
        self.checks.iter()
    }

    pub fn unread(&self) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .filter(|entry| entry.read == Read::Unread)
    }

    /// What is unread and is handed to `reader`: nobody is handed what they wrote themselves, which a session may have done
    /// to its workspace before it was the main one there.
    pub fn unread_for<'a>(&'a self, reader: &'a Writer) -> impl Iterator<Item = &'a Entry> {
        self.unread().filter(|it| it.is_for(reader))
    }

    /// What `request` was handed, when it is one of the last.
    pub fn handed_to(&self, request: &RequestId) -> Option<&Handed> {
        self.checks.iter().find(|handed| handed.request == *request)
    }

    /// Takes in a message that was just kept, after every other.
    pub(crate) fn receive(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    /// Lets go of the messages that were read and whose sender `is_gone`, so waits for no answer any more.
    pub(crate) fn drop_questions_of(&mut self, is_gone: impl Fn(&Entry) -> bool) {
        self.entries
            .retain(|entry| entry.read == Read::Unread || !is_gone(entry));
    }

    /// Nobody waits for its recipient to do something about `message` any more. It is still read once.
    pub(crate) fn close(&mut self, message: &MessageId) {
        for entry in &mut self.entries {
            if entry.message == *message {
                entry.wants = Wants::Nothing;
            }
        }
        self.entries.retain(Entry::is_left);
    }

    /// Has a question be unread again when whoever read it left it, as `is_left` says of it and of them.
    pub(crate) fn hand_on(&mut self, is_left: impl Fn(&Entry, &Writer) -> bool) {
        for entry in &mut self.entries {
            if let Read::Read { by } = &entry.read
                && is_left(entry, by)
            {
                entry.read = Read::Unread;
            }
        }
    }

    /// Marks `messages` read `by` whoever was handed them for `request`. Some may be in another mailbox that they read.
    pub(crate) fn hand_over(&mut self, request: RequestId, messages: Vec<MessageId>, by: &Writer) {
        self.mark_read(&messages, by);
        self.remember(Handed { request, messages });
    }

    /// Marks those of `messages` read `by` somebody that are in this one.
    pub(crate) fn mark_read(&mut self, messages: &[MessageId], by: &Writer) {
        let handed: BTreeSet<_> = messages.iter().collect();
        for entry in &mut self.entries {
            if entry.read == Read::Unread && handed.contains(&entry.message) {
                entry.read = Read::Read { by: by.clone() };
            }
        }
        self.entries.retain(Entry::is_left);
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

    fn entry(number: u64, read: Read, wants: Wants) -> Entry {
        Entry {
            message: format!("msg-7f3a9c-{number}").parse().unwrap(),
            safehouse: format!("sh-7f3a9c-{number}").parse().unwrap(),
            from: "claude@kp/api".parse().unwrap(),
            by: Writer::Session {
                id: "a1b2c3d4".into(),
            },
            position: number,
            read,
            wants,
        }
    }

    fn read() -> Read {
        Read::Read { by: Writer::Me }
    }

    #[test]
    fn a_message_leaves_once_it_was_read_unless_it_waits_for_an_answer() {
        let entries = vec![
            entry(1, Read::Unread, Wants::Nothing),
            entry(2, Read::Unread, Wants::AnAnswer),
            entry(3, Read::Unread, Wants::Action),
            entry(4, Read::Unread, Wants::Nothing),
        ];
        let messages: Vec<_> = entries[..3].iter().map(|it| it.message.clone()).collect();
        let mut mailbox = Mailbox::kept(Holder::Me, entries, Vec::new()).unwrap();
        let request = RequestId::new("r-00000001").unwrap();

        mailbox.hand_over(request.clone(), messages.clone(), &Writer::Me);

        assert_eq!(
            mailbox.entries(),
            [
                entry(2, read(), Wants::AnAnswer),
                entry(4, Read::Unread, Wants::Nothing)
            ]
        );
        assert_eq!(mailbox.handed_to(&request).unwrap().messages, messages);
    }

    #[test]
    fn what_is_closed_waits_no_more_and_leaves_once_it_was_read() {
        let entries = vec![
            entry(1, read(), Wants::AnAnswer),
            entry(2, Read::Unread, Wants::AnAnswer),
            entry(3, Read::Unread, Wants::Action),
        ];
        let ids: Vec<_> = entries.iter().map(|it| it.message.clone()).collect();
        let mut mailbox = Mailbox::kept(Holder::Me, entries, Vec::new()).unwrap();

        for id in &ids {
            mailbox.close(id);
        }

        assert_eq!(
            mailbox.entries(),
            [
                entry(2, Read::Unread, Wants::Nothing),
                entry(3, Read::Unread, Wants::Nothing)
            ]
        );
    }

    #[test]
    fn only_the_last_requests_are_remembered() {
        let request = |number: usize| RequestId::new(&format!("r-0000000{number}")).unwrap();
        let mut mailbox = Mailbox::empty(Holder::Me);

        for number in 0..9 {
            mailbox.hand_over(request(number), Vec::new(), &Writer::Me);
        }

        assert_eq!(mailbox.handed_to(&request(0)), None);
        assert_eq!(mailbox.checks().count(), 8);
    }

    #[test]
    fn a_mailbox_holds_no_message_that_is_done_and_none_out_of_order() {
        let read = entry(1, read(), Wants::Action);
        assert_eq!(
            Mailbox::kept(Holder::Me, vec![read.clone()], Vec::new()),
            Err(MailboxError::Done {
                message: read.message
            })
        );
        let (one, two) = (
            entry(1, Read::Unread, Wants::Nothing),
            entry(2, Read::Unread, Wants::Nothing),
        );
        assert_eq!(
            Mailbox::kept(Holder::Me, vec![two, one.clone()], Vec::new()),
            Err(MailboxError::OutOfOrder {
                message: one.message
            })
        );
    }

    #[test]
    fn a_question_waits_until_it_is_answered_and_an_escalation_until_it_is_read() {
        let waits = [
            (Read::Unread, Wants::Nothing, false),
            (Read::Unread, Wants::Action, true),
            (read(), Wants::Action, false),
            (Read::Unread, Wants::AnAnswer, true),
            (read(), Wants::AnAnswer, true),
        ];
        for (read, wants, expected) in waits {
            let entry = entry(1, read, wants);
            assert_eq!(entry.waits(), expected, "{entry:?}");
        }
    }
}
