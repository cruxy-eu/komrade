//! A safehouse that is open: its messages as they come, and how far I am known to have read them.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use komrade_control_api::StreamMessage;
use komrade_hq_shell::Timestamp;
use komrade_kernel::{Address, MessageId, SafehouseId};
use komrade_walkie_talkie_api::{
    KeptMessage, ListMessages, ListedMessages, Mark, MarkAs, Message, MessagesOf, NewestChange,
    Scope, Since, ToMark,
};
use komrade_walkie_talkie_listening::{Heard, Listening, Notice, Step};

use crate::state::{ASKS_AGAIN_AFTER, MailEvent, NoAnswer, ScopeSaid};
use crate::view::{Contact, OpensAt};

/// Whether a message is in sight, from its beginning to its end by their places on a `screen`: to its end, and from its
/// beginning when there is room for all of it. As much as `room` may be missing, for what is rounded.
pub fn is_whole(message: Range<f32>, screen: Range<f32>, room: f32) -> bool {
    let shown = message.end.min(screen.end) - message.start.max(screen.start);
    let wanted = (message.end - message.start).min(screen.end - screen.start);
    message.end <= screen.end + room && shown + room >= wanted
}

/// How many messages are asked for at once.
const AT_ONCE: usize = 100;

/// Names something that the daemon was asked or told about an open safehouse. The answer comes back with it, so a late
/// one never counts for what was asked since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestionId {
    /// Which of the safehouses that were opened in this window it is about.
    opened: u64,
    number: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    safehouse: SafehouseId,
    last_question: QuestionId,
    /// Missing until the first messages came.
    listening: Option<Listening>,
    messages: Arc<Vec<KeptMessage>>,
    contact: Contact,
    /// The question for messages whose answer did not come.
    asked: Option<QuestionId>,
    /// Where the newest message is, as far as anybody said.
    newest: Option<u64>,
    asks_again_at: Option<Timestamp>,
    /// The position of the last message whose end was on the screen.
    seen: u64,
    /// The positions of the messages that are whole on the screen now.
    on_the_screen: BTreeSet<u64>,
    /// The position of the last message, while I am at its end.
    at_the_end: Option<u64>,
    opens_at: Option<OpensAt>,
    goes_on_at: Option<usize>,
    marked: Marked,
    /// The messages that waited for me at some time since it was opened.
    waited: BTreeSet<MessageId>,
}

/// How far my mailbox was told that I read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Marked {
    /// The position up to which it knows.
    up_to: u64,
    telling: Option<Telling>,
    tells_again_at: Option<Timestamp>,
}

/// What my mailbox was told and did not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Telling {
    question: QuestionId,
    up_to: u64,
}

/// What my mailbox knows of a safehouse.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Knows<'a> {
    pub(crate) me: &'a Address,
    pub(crate) unread: usize,
    /// When the last message was sent that it knows, if it knows any.
    pub(crate) up_to: Option<Timestamp>,
}

impl Reading {
    /// The safehouse that is the one at `opened` of those that were opened in this window.
    pub(crate) fn new(safehouse: SafehouseId, opened: u64) -> Self {
        Self::after(safehouse, QuestionId { opened, number: 0 })
    }

    fn after(safehouse: SafehouseId, last_question: QuestionId) -> Self {
        Self {
            safehouse,
            last_question,
            listening: None,
            messages: Arc::default(),
            contact: Contact::Connecting,
            asked: None,
            newest: None,
            asks_again_at: None,
            seen: 0,
            on_the_screen: BTreeSet::new(),
            at_the_end: None,
            opens_at: None,
            goes_on_at: None,
            marked: Marked::default(),
            waited: BTreeSet::new(),
        }
    }

    /// Takes in what waits for me in it now.
    pub(crate) fn waits(&mut self, now: impl Iterator<Item = MessageId>) {
        self.waited.extend(now);
    }

    pub(crate) fn waited(&self) -> &BTreeSet<MessageId> {
        &self.waited
    }

    /// Which of the safehouses that were opened in this window it is.
    pub(crate) fn opened(&self) -> u64 {
        self.last_question.opened
    }

    pub(crate) fn messages(&self) -> &Arc<Vec<KeptMessage>> {
        &self.messages
    }

    /// Whether every message that is known to be there was read.
    pub(crate) fn has_all(&self) -> bool {
        self.listening.is_some() && self.asked.is_none()
    }

    /// Whether `message` would be among the messages if it could be read. One that came since I was here last is not, until
    /// the stream says that there is more.
    pub(crate) fn is_past(&self, message: &MessageId) -> bool {
        // The position of a message is the number in its ID.
        self.has_all() && self.last() >= Some(message.number().get())
    }

    pub(crate) fn is_on_the_screen(&self, message: &MessageId) -> bool {
        let mut messages = self.messages.iter();
        let kept = messages.find(|it| it.message.as_ref().is_some_and(|it| it.id == *message));
        kept.is_some_and(|it| self.on_the_screen.contains(&it.position))
    }

    pub(crate) fn opens_at(&self) -> Option<OpensAt> {
        self.opens_at
    }

    pub(crate) fn goes_on_at(&self) -> Option<usize> {
        self.goes_on_at
    }

    /// Goes on to the first message that came since I was at the end. What does not fit under it is for me to scroll to.
    pub(crate) fn goes_on(&mut self) {
        let Some(end) = self.at_the_end else {
            return;
        };
        if self.last().is_some_and(|last| last > end) {
            self.at_the_end = None;
            self.goes_on_at = self.messages.iter().position(|it| it.position > end);
        }
    }

    fn last(&self) -> Option<u64> {
        self.messages.last().map(|it| it.position)
    }

    /// Has it open at the first message to me that I did not read, as my mailbox `knows` them, once all messages are there.
    /// When some of those cannot be found, one that cannot be read may be to me too. The mailbox may be behind the
    /// messages: one to me that it does not know yet is unread.
    pub(crate) fn opens(&mut self, knows: &Knows<'_>) {
        if self.opens_at.is_some() || !self.has_all() {
            return;
        }
        let messages = || {
            self.messages
                .iter()
                .map(|it| it.message.as_ref())
                .enumerate()
        };
        let to_me = |message: &Message| message.to == *knows.me;
        let is_later = |message: &Message| knows.up_to.is_none_or(|it| message.sent_at > it);
        let later = messages().find(|(_, it)| it.is_some_and(|it| to_me(it) && is_later(it)));
        let later = later.map(|(at, _)| at);
        let known = || messages().take(later.unwrap_or(usize::MAX));
        let of_mine = known().filter(|(_, it)| it.is_some_and(to_me));
        let of_mine: Vec<_> = of_mine.map(|(at, _)| at).collect();
        let first = match of_mine.len().checked_sub(knows.unread) {
            Some(read) => of_mine.get(read).copied(),
            None => known()
                .find(|(_, it)| it.is_none_or(to_me))
                .map(|(at, _)| at),
        };
        let first = first.or(later);
        self.opens_at = Some(match first {
            Some(at) => OpensAt::Unread(at),
            None => {
                // More may come before it is drawn.
                self.at_the_end = self.last();
                OpensAt::End
            }
        });
    }

    /// The messages up to the one at `up_to` were on the screen, and the end of none after it is there now. Those at `whole`
    /// are there from their beginning to their end.
    pub(crate) fn was_on_the_screen(&mut self, up_to: Option<u64>, whole: BTreeSet<u64>) {
        self.on_the_screen = whole;
        self.seen = self.seen.max(up_to.unwrap_or_default());
        // I am where I was when others came under it meanwhile.
        let is_there = |it: &u64| Some(*it) == self.last() || Some(*it) == self.at_the_end;
        self.at_the_end = up_to.filter(is_there);
    }

    pub(crate) fn contact(&self) -> &Contact {
        &self.contact
    }

    pub(crate) fn said(&mut self, said: ScopeSaid) -> Option<MailEvent> {
        let heard = match said {
            ScopeSaid::Message(StreamMessage::Snapshot(snapshot)) => {
                self.newest = snapshot.state.position;
                Heard::Opened(self.newest)
            }
            ScopeSaid::Message(StreamMessage::Resync(snapshot)) => {
                self.newest = self.newest.max(snapshot.state.position);
                Heard::Newest(self.newest)
            }
            ScopeSaid::Message(StreamMessage::Change(change)) => {
                let NewestChange::Newest { position } = change.change;
                self.newest = self.newest.max(Some(position));
                Heard::Newest(self.newest)
            }
            ScopeSaid::Ended { reason } => {
                self.asked = None;
                self.asks_again_at = None;
                return self.lost(reason);
            }
        };
        // What came meanwhile is looked at once the answer is there.
        if self.asked.is_some() {
            return None;
        }
        match self.listening {
            Some(_) => self.hears(heard),
            None => Some(self.asks_for_all()),
        }
    }

    /// Takes the answer to a [`MailEvent::MessagesAsked`]. One that nobody waits for any more says nothing.
    pub(crate) fn answered(
        &mut self,
        question: QuestionId,
        answer: Result<ListedMessages, NoAnswer>,
        now: Timestamp,
    ) -> Option<MailEvent> {
        self.asked.take_if(|asked| *asked == question)?;
        let listed = match answer {
            Ok(listed) => listed,
            Err(no_answer) => {
                let reason = match no_answer {
                    NoAnswer::NotNow { reason } => {
                        self.asks_again_at = Some(now + ASKS_AGAIN_AFTER);
                        reason
                    }
                    NoAnswer::Refused { reason } => reason,
                };
                return self.lost(reason);
            }
        };
        let event = match self.listening {
            Some(_) => self.hears(Heard::Messages(Box::new(listed))),
            None => {
                let (listening, steps) = Listening::start(listed);
                self.listening = Some(listening);
                self.contact = Contact::Live;
                self.carries_out(steps)
            }
        };
        event.or_else(|| self.hears(Heard::Newest(self.newest)))
    }

    /// When it has to be told that time passed, while it is in sight.
    pub(crate) fn wakes_at(&self) -> Option<Timestamp> {
        let tells_again_at = self.marked.tells_again_at;
        self.asks_again_at.into_iter().chain(tells_again_at).min()
    }

    pub(crate) fn time_passed(&mut self, now: Timestamp) -> Option<MailEvent> {
        let is_due = |at: Option<Timestamp>| at.is_some_and(|it| it <= now);
        if is_due(self.marked.tells_again_at) {
            self.marked.tells_again_at = None;
        }
        if !is_due(self.asks_again_at) {
            return None;
        }
        self.asks_again_at = None;
        match self.listening {
            Some(_) => self.hears(Heard::Opened(self.newest)),
            None => Some(self.asks_for_all()),
        }
    }

    /// Has my mailbox know that I read what was on the screen, when `unread` of it is not known to be read. What still comes is
    /// waited for.
    pub(crate) fn marks(&mut self, unread: usize) -> Option<MailEvent> {
        let mut positions = self.messages.iter().rev().map(|it| it.position);
        let seen = positions.find(|it| *it <= self.seen)?;
        let is_waited_for = self.asked.is_some()
            || self.marked.telling.is_some()
            || self.marked.tells_again_at.is_some();
        if unread == 0 || is_waited_for || seen <= self.marked.up_to {
            return None;
        }
        let question = self.next_question();
        self.marked.telling = Some(Telling {
            question,
            up_to: seen,
        });
        Some(MailEvent::MarkAsked {
            question,
            safehouse: self.safehouse.clone(),
            mark: Mark {
                what: ToMark::Safehouse {
                    safehouse: self.safehouse.clone(),
                    up_to: seen,
                },
                r#as: MarkAs::Read,
            },
        })
    }

    pub(crate) fn marked(
        &mut self,
        question: QuestionId,
        answer: Result<(), NoAnswer>,
        now: Timestamp,
    ) {
        let telling = &mut self.marked.telling;
        let Some(told) = telling.take_if(|it| it.question == question) else {
            return;
        };
        match answer {
            Err(NoAnswer::NotNow { .. }) => {
                self.marked.tells_again_at = Some(now + ASKS_AGAIN_AFTER);
            }
            // One that is refused is so until there is another message.
            Ok(()) | Err(NoAnswer::Refused { .. }) => self.marked.up_to = told.up_to,
        }
    }

    fn hears(&mut self, heard: Heard) -> Option<MailEvent> {
        let steps = self.listening.as_mut()?.handle(heard);
        self.carries_out(steps)
    }

    fn carries_out(&mut self, steps: Vec<Step>) -> Option<MailEvent> {
        for step in steps {
            match step {
                Step::Show(message) => {
                    self.newest = self.newest.max(Some(message.position));
                    Arc::make_mut(&mut self.messages).push(*message);
                }
                Step::Say(Notice::Lost { reason }) => self.contact = Contact::Lost { reason },
                Step::Say(Notice::Back { .. }) => self.contact = Contact::Live,
                // What was shown may not be what the daemon has now.
                Step::Say(Notice::Older) => {
                    *self = Self::after(self.safehouse.clone(), self.last_question);
                    return Some(self.asks_for_all());
                }
                Step::Say(Notice::Renamed { .. }) => {}
                Step::Ask(list) => return Some(self.asks(list)),
            }
        }
        None
    }

    fn lost(&mut self, reason: String) -> Option<MailEvent> {
        self.contact = Contact::Lost {
            reason: reason.clone(),
        };
        self.hears(Heard::Lost { reason })
    }

    fn asks_for_all(&mut self) -> MailEvent {
        self.asks(ListMessages {
            of: MessagesOf::Scope(Scope::Safehouse {
                id: self.safehouse.clone(),
            }),
            since: Since::After(0),
            most: AT_ONCE,
        })
    }

    fn next_question(&mut self) -> QuestionId {
        self.last_question.number += 1;
        self.last_question
    }

    fn asks(&mut self, list: ListMessages) -> MailEvent {
        self.asks_again_at = None;
        let question = self.next_question();
        self.asked = Some(question);
        MailEvent::MessagesAsked {
            question,
            safehouse: self.safehouse.clone(),
            list,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_whole_when_its_end_is_there_with_as_much_as_there_is_room_for() {
        let is_whole = |message| is_whole(message, 100.0..500.0, 1.);
        assert!(is_whole(100.0..500.0));
        assert!(is_whole(100.5..500.5), "it is rounded");
        assert!(!is_whole(90.0..200.0), "its beginning is above");
        assert!(!is_whole(300.0..510.0), "its end is below");
        assert!(!is_whole(10.0..90.0), "it was scrolled past");

        assert!(
            is_whole(-300.0..500.0),
            "it is taller, and its end is there"
        );
        assert!(
            !is_whole(100.0..900.0),
            "it is taller, and I am at its beginning"
        );
        assert!(!is_whole(-400.0..400.0), "there is room for more of it");
    }
}
