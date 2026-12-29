//! What I send to a message of the open safehouse: which message it is, and where the keys are meanwhile. What I have for
//! it is held by the app, for every feature.

use komrade_hq_replies::{ChosenOption, Draft, Leaves, ReplyCommand};
use komrade_kernel::{Address, MessageId, SafehouseId};
use komrade_walkie_talkie_api::{Kind, MailText, Message, Writer};

use crate::reading::Reading;
use crate::state::{MailCommand, MailEvent, MailState};
use crate::view::{Over, ReplyAt, ReplyIs, ReplyView};

/// Which message I want to write to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyTo {
    /// The one that I am at, or the one that another screen opened, or the oldest question that waits for me, or else the
    /// newest message to me.
    TheNext,
    This(MessageId),
}

/// The reply that I am at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answering {
    message: MessageId,
    safehouse: SafehouseId,
    keys: Keys,
    /// Who wrote the message, and what a reply to it is, as was last known: the messages may be on their way again.
    to: Address,
    is: ReplyIs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keys {
    Options,
    Field,
}

/// The options that a key can choose, by the key.
pub(crate) fn option_of(key: &str) -> Option<usize> {
    let number = key.parse().ok()?;
    (key.len() == 1 && (1..=8).contains(&number)).then_some(number)
}

impl MailState {
    /// What `command` does with a reply, or none when it is about something else.
    pub(crate) fn answers(&mut self, command: &MailCommand) -> Option<Vec<MailEvent>> {
        let events = match command {
            MailCommand::Reply(to) => self.goes_to(to),
            MailCommand::ChooseOption { number } => match self.asks_with_option(*number) {
                Some(message) if self.is_on_the_screen(&message) => {
                    self.chooses(Some(message), *number)
                }
                Some(message) => {
                    self.brings_in_sight(message);
                    Vec::new()
                }
                None => Vec::new(),
            },
            MailCommand::ChooseOptionOf { message, number } => {
                self.chooses(Some(message.clone()), *number)
            }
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
    fn goes_to(&mut self, to: &ReplyTo) -> Vec<MailEvent> {
        let message = match to {
            ReplyTo::TheNext => self.next_to_reply_to(),
            ReplyTo::This(id) => self.message(id).map(|it| self.is_for(it).id.clone()),
        };
        let Some(message) = message else {
            return Vec::new();
        };
        let is_closed = self.is_closed(&message);
        let events = self.is_at(Some(message.clone()), Keys::Field);
        // What became of my answer stands at the question, and not at the message that says that its asker went on.
        let is_elsewhere = matches!(to, ReplyTo::This(id) if *id != message);
        if (!is_closed || is_elsewhere) && !self.is_on_the_screen(&message) {
            self.brings_in_sight(message);
        }
        events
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
        let writes = answering.filter(|it| it.keys == Keys::Field)?;
        Some(&writes.message)
    }

    pub(crate) fn is_writing(&self) -> bool {
        self.writes_to().is_some()
    }

    pub(crate) fn is_at_a_reply(&self) -> bool {
        self.answering.is_some()
    }

    /// Goes to the reply to `message`, unless what I have for that is on its way.
    fn is_at(&mut self, message: Option<MessageId>, keys: Keys) -> Vec<MailEvent> {
        let Some(message) = message.filter(|it| !self.is_closed(it)) else {
            return Vec::new();
        };
        let about = self.message(&message);
        let about =
            about.and_then(|it| Some((it.safehouse.clone(), it.from.clone(), self.reply_is(it)?)));
        let Some((safehouse, to, is)) = about else {
            return Vec::new();
        };
        let was_writing = self.is_writing();
        self.answering = Some(Answering {
            message,
            safehouse,
            keys,
            to,
            is,
        });
        match (was_writing, keys) {
            (false, Keys::Field) => vec![MailEvent::FieldEntered],
            (true, Keys::Options) => vec![MailEvent::FieldLeft],
            (false, Keys::Options) | (true, Keys::Field) => Vec::new(),
        }
    }

    fn chooses(&mut self, message: Option<MessageId>, number: usize) -> Vec<MailEvent> {
        let chosen = message.and_then(|message| {
            let says = self.option(&message, number)?.clone();
            Some((message, ChosenOption { number, says }))
        });
        let Some((message, option)) = chosen.filter(|(message, _)| !self.is_closed(message)) else {
            return Vec::new();
        };
        let draft = self.drafts.of(&message);
        let is_let_go_of = draft.and_then(|it| it.option.as_ref()) == Some(&option);
        // A click on an option leaves the keys in the field that I write in.
        let keys = match self.writes_to() == Some(&message) {
            true => Keys::Field,
            false => Keys::Options,
        };
        let mut events = self.is_at(Some(message.clone()), keys);
        events.push(MailEvent::Reply(ReplyCommand::Choose {
            message,
            option: (!is_let_go_of).then_some(option),
        }));
        events
    }

    /// Whether there is something for `message` that can go out.
    fn has_something_for(&self, message: &MessageId) -> bool {
        let draft = self.drafts.of(message);
        draft.is_some_and(|it| !it.is_empty() && !it.is_closed())
    }

    fn sends(&mut self, message: MessageId) -> Vec<MailEvent> {
        self.has_sent_for(&message);
        let left = self.leaves_the_reply();
        let sends = MailEvent::Reply(ReplyCommand::Send {
            message,
            leaves: Leaves::AtOnce,
        });
        left.into_iter().chain([sends]).collect()
    }

    /// Whether `message` is on the screen with all that I can choose from.
    fn is_on_the_screen(&self, message: &MessageId) -> bool {
        let reading = self.reading_in_sight();
        reading.is_some_and(|it| it.is_on_the_screen(message))
    }

    pub(crate) fn brings_in_sight(&mut self, message: MessageId) {
        self.brought += 1;
        let number = self.brought;
        self.brings = Some(Brings { message, number });
    }

    pub(crate) fn leaves_the_reply(&mut self) -> Option<MailEvent> {
        let was_writing = self.is_writing();
        self.answering = None;
        was_writing.then_some(MailEvent::FieldLeft)
    }

    /// Leaves the options of `message`, which take no answer any more. What I write to it is mine to leave.
    pub(crate) fn leaves_the_options_of(&mut self, message: &MessageId) {
        self.answering
            .take_if(|it| it.message == *message && it.keys == Keys::Options);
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
        match self
            .message(&answering.message)
            .and_then(|it| self.reply_is(it))
        {
            Some(is) => {
                self.answering.as_mut()?.is = is;
                None
            }
            None if self.reading_in_sight().is_some_and(Reading::has_all) => {
                self.leaves_the_reply()
            }
            None => None,
        }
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

    pub(crate) fn message(&self, id: &MessageId) -> Option<&Message> {
        self.open_messages().find(|it| it.id == *id)
    }

    fn waits_for_an_answer(&self, message: &Message) -> bool {
        let mut waits = self.mine().into_iter().flat_map(|it| &it.waits);
        message.kind == Kind::Question && waits.any(|it| it.message == message.id)
    }

    /// Whether an answer to `question` is among the messages.
    fn has_an_answer(&self, question: &Message) -> bool {
        self.open_messages()
            .any(|it| it.kind == Kind::Answer && it.in_reply_to.as_ref() == Some(&question.id))
    }

    /// Whether `message` was sent to me before the last one that my mailbox knows of, so that it would say whether that
    /// waits. The two come on streams of their own.
    fn is_known_to_my_mailbox(&self, message: &Message) -> bool {
        let is_mine = self.mine().is_some_and(|it| it.me == message.to);
        let up_to = self.mailbox_knows_up_to(&message.safehouse);
        is_mine && up_to.is_some_and(|it| message.sent_at <= it)
    }

    /// Why the question `message` to me does not wait any more, when that is known.
    fn is_over(&self, message: &Message) -> Option<Over> {
        let is_mine = self.mine().is_some_and(|it| it.me == message.to);
        if message.kind != Kind::Question || !is_mine || self.waits_for_an_answer(message) {
            None
        } else if self.has_an_answer(message) {
            Some(Over::Answered)
        } else {
            let is_known = self.is_known_to_my_mailbox(message);
            is_known.then_some(Over::WaitsNoMore)
        }
    }

    /// Whether nobody answered the escalation `message` to me. It waits until I read it, and my reply is its answer also after
    /// that.
    fn is_an_open_escalation_to_me(&self, message: &Message) -> bool {
        let is_mine = self.mine().is_some_and(|it| it.me == message.to);
        message.kind == Kind::Escalation && is_mine && !self.has_an_answer(message)
    }

    /// Whether a reply to `message`, which is not known to be open, may be its answer and close it.
    fn may_be_answered(&self, message: &Message) -> bool {
        let wants_one = match message.kind {
            Kind::Question | Kind::Escalation => true,
            Kind::Note | Kind::TakenBack | Kind::WentOn | Kind::Answer | Kind::Unknown => false,
        };
        wants_one && !self.has_an_answer(message)
    }

    /// What a reply that I write because of `message` is for: the question itself, when that says that its asker went on
    /// without me, because a reply to that is a note and turns nothing round.
    fn is_for<'m>(&'m self, message: &'m Message) -> &'m Message {
        let went_on = Some(message).filter(|it| it.kind == Kind::WentOn);
        let question = went_on.and_then(|it| self.message(it.in_reply_to.as_ref()?));
        question.unwrap_or(message)
    }

    /// What a reply to `message` is, or none when that is mine.
    fn reply_is(&self, message: &Message) -> Option<ReplyIs> {
        if message.written_by == Writer::User {
            return None;
        }
        Some(if self.waits_for_an_answer(message) {
            ReplyIs::Answer
        } else if let Some(over) = self.is_over(message) {
            ReplyIs::After(over)
        } else if self.is_an_open_escalation_to_me(message) {
            ReplyIs::Answer
        } else if self.may_be_answered(message) {
            ReplyIs::MayAnswer
        } else {
            ReplyIs::Reply
        })
    }

    /// The message at which another screen opened the safehouse, for as long as it wants an answer of mine.
    fn opened_and_open(&self) -> Option<&Message> {
        let message = self.message(self.opened_at()?)?;
        (self.wants_an_answer(message) && !self.is_closed(&message.id)).then_some(message)
    }

    /// Whether `message` waits for me still, or went on without me, which I can turn round.
    pub(crate) fn wants_an_answer(&self, message: &Message) -> bool {
        let went_on = || {
            let mut went_on = self.mine().into_iter().flat_map(|it| &it.went_on);
            went_on.any(|it| it.question.message == message.id)
        };
        self.waits_for_an_answer(message) || self.is_an_open_escalation_to_me(message) || went_on()
    }

    /// The message that [`ReplyTo::TheNext`] goes to.
    pub(crate) fn next_to_reply_to(&self) -> Option<MessageId> {
        let is_free = |it: &&Message| !self.is_closed(&it.id);
        let mut asks = self.open_messages().filter(is_free);
        let asks = asks.find(|it| self.waits_for_an_answer(it));
        let newest = || {
            let me = &self.mine()?.me;
            let to_me = |it: &&Message| it.written_by != Writer::User && it.to == *me;
            let messages = self.open_messages().rev().filter(to_me);
            messages.map(|it| self.is_for(it)).find(is_free)
        };
        let at = self.answering.as_ref().map(|it| it.message.clone());
        at.or_else(|| self.opened_and_open().map(|it| it.id.clone()))
            .or_else(|| Some(asks.or_else(newest)?.id.clone()))
    }

    /// The question that a key chooses the option `number` of.
    pub(crate) fn asks_with_option(&self, number: usize) -> Option<MessageId> {
        let at = self.answering.as_ref().map(|it| &it.message);
        let mut asks = self.open_messages().filter(|it| !self.is_closed(&it.id));
        let first = || {
            asks.find(|it| self.waits_for_an_answer(it))
                .map(|it| &it.id)
        };
        let opened = || self.opened_and_open().map(|it| &it.id);
        let message = at.or_else(opened).or_else(first)?;
        self.option(message, number).map(|_| message.clone())
    }

    /// The option `number` of a question that waits for me.
    fn option(&self, message: &MessageId, number: usize) -> Option<&MailText> {
        let message = self.message(message)?;
        let asks = message.asks.as_ref()?;
        let option = &asks.options.get(number.checked_sub(1)?)?.answer;
        self.waits_for_an_answer(message).then_some(option)
    }

    /// The questions to me in the open safehouse that do not wait any more, and why.
    pub(crate) fn questions_that_are_over(&self) -> Vec<(MessageId, Over)> {
        let over = |it: &Message| Some((it.id.clone(), self.is_over(it)?));
        self.open_messages().filter_map(over).collect()
    }

    fn reply_view(&self, message: &MessageId, to: &Address, is: ReplyIs) -> ReplyView {
        let answering = self.answering.as_ref();
        let is_at = match answering.filter(|it| it.message == *message) {
            Some(answering) => match answering.keys {
                Keys::Options => ReplyAt::Options,
                Keys::Field => ReplyAt::Field,
            },
            None => ReplyAt::Elsewhere,
        };
        ReplyView {
            message: message.clone(),
            to: to.clone(),
            is,
            draft: self.drafts.of(message).cloned().unwrap_or_default(),
            is_at,
        }
    }

    pub(crate) fn replies(&self) -> Vec<ReplyView> {
        let of_messages = self.open_messages().filter_map(|message| {
            let is = self.reply_is(message)?;
            let has_a_draft = self.drafts.of(&message.id).is_some();
            let reply = self.reply_view(&message.id, &message.from, is);
            let waits = self.waits_for_an_answer(message);
            let is_shown = waits || has_a_draft || reply.is_at != ReplyAt::Elsewhere;
            is_shown.then_some(reply)
        });
        of_messages.collect()
    }

    /// The one of `replies` that the field under the messages is for, or one that I did not begin.
    pub(crate) fn field(&self, replies: &[ReplyView]) -> Option<ReplyView> {
        let id = self.next_to_reply_to()?;
        let begun = replies.iter().find(|it| it.message == id).cloned();
        begun.or_else(|| {
            let Some(message) = self.message(&id) else {
                // The field keeps the keys while its message is on its way again.
                let at = self.answering.as_ref()?;
                return Some(self.reply_view(&at.message, &at.to, at.is));
            };
            let is = self.reply_is(message)?;
            Some(self.reply_view(&message.id, &message.from, is))
        })
    }
}

/// The message that the view scrolls to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brings {
    pub message: MessageId,
    /// Another one each time that it does.
    pub number: u64,
}
