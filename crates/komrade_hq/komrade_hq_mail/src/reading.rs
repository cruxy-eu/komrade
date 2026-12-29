//! A safehouse that is open: its messages as they come, and how far I am known to have read them.

use std::sync::Arc;

use komrade_control_api::StreamMessage;
use komrade_hq_shell::Timestamp;
use komrade_kernel::SafehouseId;
use komrade_walkie_talkie_api::{
    KeptMessage, ListMessages, ListedMessages, Mark, MarkAs, MessagesOf, NewestChange, Scope, Since,
};
use komrade_walkie_talkie_listening::{Heard, Listening, Notice, Step};

use crate::state::{ASKS_AGAIN_AFTER, MailEvent, NoAnswer, ScopeSaid};
use crate::view::Contact;

/// How many messages are asked for at once.
const AT_ONCE: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    safehouse: SafehouseId,
    /// Missing until the first messages came.
    listening: Option<Listening>,
    messages: Arc<Vec<KeptMessage>>,
    contact: Contact,
    /// The position after which messages are asked for, while the answer did not come.
    asked: Option<u64>,
    /// Where the newest message is, as far as anybody said.
    newest: Option<u64>,
    asks_again_at: Option<Timestamp>,
    marked: Marked,
}

/// How far my mailbox was told that I read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Marked {
    /// The position up to which it knows.
    up_to: u64,
    /// The one that it was told and did not answer.
    telling: Option<u64>,
    tells_again_at: Option<Timestamp>,
}

impl Reading {
    pub(crate) fn new(safehouse: SafehouseId) -> Self {
        Self {
            safehouse,
            listening: None,
            messages: Arc::default(),
            contact: Contact::Connecting,
            asked: None,
            newest: None,
            asks_again_at: None,
            marked: Marked::default(),
        }
    }

    pub(crate) fn messages(&self) -> &Arc<Vec<KeptMessage>> {
        &self.messages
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
        answer: Result<ListedMessages, NoAnswer>,
        now: Timestamp,
    ) -> Option<MailEvent> {
        let asked = self.asked?;
        let listed = match answer {
            Ok(listed) if listed.after != asked => return None,
            Ok(listed) => listed,
            Err(no_answer) => {
                self.asked = None;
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
        self.asked = None;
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

    /// Has my mailbox know that I read what is shown, when `unread` of it is not known to be read. What still comes is
    /// waited for.
    pub(crate) fn marks(&mut self, unread: usize) -> Option<MailEvent> {
        let shown = self.messages.last()?.position;
        let is_waited_for = self.asked.is_some()
            || self.marked.telling.is_some()
            || self.marked.tells_again_at.is_some();
        if unread == 0 || is_waited_for || shown <= self.marked.up_to {
            return None;
        }
        self.marked.telling = Some(shown);
        Some(MailEvent::MarkAsked(Mark {
            safehouse: self.safehouse.clone(),
            up_to: shown,
            r#as: MarkAs::Read,
        }))
    }

    pub(crate) fn marked(&mut self, answer: Result<(), NoAnswer>, now: Timestamp) {
        let Some(told) = self.marked.telling.take() else {
            return;
        };
        match answer {
            Err(NoAnswer::NotNow { .. }) => {
                self.marked.tells_again_at = Some(now + ASKS_AGAIN_AFTER);
            }
            // One that is refused is so until there is another message.
            Ok(()) | Err(NoAnswer::Refused { .. }) => self.marked.up_to = told,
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
                    *self = Self::new(self.safehouse.clone());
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

    fn asks(&mut self, list: ListMessages) -> MailEvent {
        self.asks_again_at = None;
        self.asked = match list.since {
            Since::After(position) => Some(position),
            Since::Last(_) => None,
        };
        MailEvent::MessagesAsked {
            safehouse: self.safehouse.clone(),
            list,
        }
    }
}
