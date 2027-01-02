//! What I send to a message of the open safehouse: which message it is, and where the keys are meanwhile. What I have for
//! it is held by the app, for every feature.

use crate::replies::{Draft, ReplyCommand};
use komrade_kernel::{Address, MessageId, SafehouseId};
use komrade_walkie_talkie_api::{Message, Writer};

use crate::reading::Reading;
use crate::state::{MailCommand, MailEvent, MailState};
use crate::view::{ReplyAt, ReplyView, Writing};

/// Which message I want to write to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyTo {
    /// The one that I am at, or else the newest message to me.
    TheNext,
    This(MessageId),
}

/// The reply that I am at, whose field has the keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answering {
    message: MessageId,
    safehouse: SafehouseId,
    /// Who wrote the message, which may be on its way again.
    to: Address,
}

impl MailState {
    /// What `command` does with a reply, or none when it is about something else.
    pub(crate) fn answers(&mut self, command: &MailCommand) -> Option<Vec<MailEvent>> {
        let events = match command {
            MailCommand::Reply(to) => self.goes_to(to).into_iter().collect(),
            MailCommand::Write { words } => {
                let written = self.writes_to().map(|message| ReplyCommand::Write {
                    message: message.clone(),
                    words: words.clone(),
                });
                written.map(MailEvent::Reply).into_iter().collect()
            }
            MailCommand::Send => {
                let message = self.answering.as_ref().map(|it| it.message.clone());
                self.sends_what_i_see(message)
            }
            MailCommand::SendTo { message } => self.sends_what_i_see(Some(message.clone())),
            MailCommand::CopyReply { message } => {
                let draft = self.drafts.of(message);
                let copied = draft.map(|it| MailEvent::Copied { text: it.body() });
                copied.into_iter().collect()
            }
            MailCommand::LetGoOfReply { message } => {
                let message = message.clone();
                vec![MailEvent::Reply(ReplyCommand::LetGo { message })]
            }
            MailCommand::LeaveReply => self.leaves_the_reply().into_iter().collect(),
            // The keys go to the other field.
            MailCommand::OpenSearch => {
                self.answering = None;
                return None;
            }
            _ => return None,
        };
        Some(events)
    }

    /// Puts the keys in the field for the message that `to` names. That message comes in sight, so I see what I write to and
    /// can send it then.
    fn goes_to(&mut self, to: &ReplyTo) -> Option<MailEvent> {
        let message = match to {
            ReplyTo::TheNext => self.next_to_reply_to(),
            ReplyTo::This(id) => Some(id.clone()),
        };
        let message = message?;
        let is_closed = self.is_closed(&message);
        let event = self.is_at(&message);
        if !is_closed && !self.is_on_the_screen(&message) {
            self.brings_in_sight(message);
        }
        event
    }

    /// Sends what I have for `message`, unless that is not on the screen: then it comes there, and nothing is sent.
    fn sends_what_i_see(&mut self, message: Option<MessageId>) -> Vec<MailEvent> {
        match message.filter(|it| self.has_something_for(it)) {
            Some(message) if self.is_on_the_screen(&message) => self.sends(message),
            Some(message) => {
                self.brings_in_sight(message);
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    /// The message whose field has the keys.
    fn writes_to(&self) -> Option<&MessageId> {
        let answering = self.answering.as_ref();
        Some(&answering?.message)
    }

    pub(crate) fn is_writing(&self) -> bool {
        self.writes_to().is_some()
    }

    /// Goes to the reply to `message`, unless what I have for that is on its way.
    fn is_at(&mut self, message: &MessageId) -> Option<MailEvent> {
        let about = self.message(message).filter(|it| self.can_reply_to(it));
        let about = about.map(|it| (it.safehouse.clone(), it.from.clone()));
        let (safehouse, to) = about.filter(|_| !self.is_closed(message))?;
        let was_writing = self.is_writing();
        self.answering = Some(Answering {
            message: message.clone(),
            safehouse,
            to,
        });
        (!was_writing).then_some(MailEvent::FieldEntered)
    }

    /// Whether there is something for `message` that can go out.
    fn has_something_for(&self, message: &MessageId) -> bool {
        let draft = self.drafts.of(message);
        draft.is_some_and(|it| !it.is_empty() && !it.is_closed())
    }

    fn sends(&mut self, message: MessageId) -> Vec<MailEvent> {
        let left = self.leaves_the_reply();
        let sends = MailEvent::Reply(ReplyCommand::Send { message });
        left.into_iter().chain([sends]).collect()
    }

    /// Whether all of `message` is on the screen.
    fn is_on_the_screen(&self, message: &MessageId) -> bool {
        let reading = self.reading_in_sight();
        reading.is_some_and(|it| it.is_on_the_screen(message))
    }

    fn brings_in_sight(&mut self, message: MessageId) {
        let number = self.brings.as_ref().map_or(0, |it| it.number) + 1;
        self.brings = Some(Brings { message, number });
    }

    fn leaves_the_reply(&mut self) -> Option<MailEvent> {
        let was_writing = self.is_writing();
        self.answering = None;
        was_writing.then_some(MailEvent::FieldLeft)
    }

    /// The keys went somewhere else in the window, which the app knows.
    pub(crate) fn keys_left(&mut self) {
        self.answering = None;
    }

    /// Leaves the reply once its safehouse is not open any more, and once all messages are read and its message is not
    /// among them. Whatever else becomes of the message, only I leave it: what I type would run commands.
    pub(crate) fn leaves_a_reply_that_is_over(&mut self) -> Option<MailEvent> {
        let answering = self.answering.as_ref()?;
        // The keys went with the mail.
        let Some(list) = self.list_in_sight() else {
            self.answering = None;
            return None;
        };
        let is_open = list
            .selected()
            .is_some_and(|it| *it.id() == answering.safehouse);
        if !is_open {
            return self.leaves_the_reply();
        }
        let is_gone = self.message(&answering.message).is_none()
            && self.reading_in_sight().is_some_and(Reading::has_all);
        is_gone.then(|| self.leaves_the_reply()).flatten()
    }

    /// Not to what I wrote myself, and to nothing where I only read.
    fn can_reply_to(&self, message: &Message) -> bool {
        let is_begun =
            || self.writes_to() == Some(&message.id) || self.drafts.of(&message.id).is_some();
        let writes_here = match self.writing() {
            Some(Writing::Open) => true,
            Some(Writing::NotKnown) => is_begun(),
            Some(Writing::ReadOnly) | None => false,
        };
        writes_here && message.written_by != Writer::User
    }

    fn is_closed(&self, message: &MessageId) -> bool {
        self.drafts.of(message).is_some_and(Draft::is_closed)
    }

    /// The messages of the open safehouse that can be read, the oldest first.
    fn open_messages(&self) -> impl DoubleEndedIterator<Item = &Message> {
        let reading = self.reading_in_sight().map(Reading::messages);
        let messages = reading.into_iter().flat_map(|it| it.iter());
        messages.filter_map(|it| it.message.as_ref())
    }

    fn message(&self, id: &MessageId) -> Option<&Message> {
        self.open_messages().find(|it| it.id == *id)
    }

    /// The message that [`ReplyTo::TheNext`] goes to.
    pub(crate) fn next_to_reply_to(&self) -> Option<MessageId> {
        let newest = || {
            let me = &self.mine()?.me;
            let is_it =
                |it: &&Message| self.can_reply_to(it) && it.to == *me && !self.is_closed(&it.id);
            self.open_messages().rev().find(is_it)
        };
        let at = self.writes_to().cloned();
        at.or_else(|| Some(newest()?.id.clone()))
    }

    fn reply_view(&self, message: &MessageId, to: &Address) -> ReplyView {
        ReplyView {
            message: message.clone(),
            to: to.clone(),
            draft: self.drafts.of(message).cloned().unwrap_or_default(),
            is_at: match self.writes_to() == Some(message) {
                true => ReplyAt::Field,
                false => ReplyAt::Elsewhere,
            },
        }
    }

    /// What I began, for each message that I can reply to.
    pub(crate) fn replies(&self) -> Vec<ReplyView> {
        let messages = self.open_messages().filter(|it| self.can_reply_to(it));
        let replies = messages.map(|it| self.reply_view(&it.id, &it.from));
        let is_begun =
            |it: &ReplyView| self.drafts.of(&it.message).is_some() || it.is_at == ReplyAt::Field;
        replies.filter(is_begun).collect()
    }

    /// The reply that the field under the messages is for, also when I did not begin it.
    pub(crate) fn field(&self) -> Option<ReplyView> {
        let id = self.next_to_reply_to()?;
        let to = match self.message(&id) {
            Some(message) => &message.from,
            // The field keeps the keys while its message is on its way again.
            None => &self.answering.as_ref()?.to,
        };
        Some(self.reply_view(&id, to))
    }
}

/// The message that the view scrolls to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brings {
    pub message: MessageId,
    /// Another one each time that it does.
    pub number: u64,
}
