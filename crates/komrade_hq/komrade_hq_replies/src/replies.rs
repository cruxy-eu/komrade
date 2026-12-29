//! The state: what I have for each message, and the requests that are not known to be done.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::TimeDelta;
use komrade_hq_shell::Timestamp;
use komrade_kernel::MessageId;
use komrade_walkie_talkie_api::MailText;

use crate::draft::{ChosenOption, Draft, Drafts, RequestNumber, Sending, Standing};
use crate::held::{Became, Fate, Held, Holds, Leaves, Mailbox, Questions};

/// How long after a request without an answer the same one goes out again. It does so before when the daemon is heard.
pub const ASKS_AGAIN_AFTER: TimeDelta = TimeDelta::seconds(10);

/// What I do with a reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyCommand {
    /// I chose this answer of the question `message`, or none of them.
    Choose {
        message: MessageId,
        option: Option<ChosenOption>,
    },
    /// This is what I have in the field of `message`.
    Write { message: MessageId, words: MailText },
    /// Send what I have for `message`. It does nothing when that is nothing, or is on its way.
    Send { message: MessageId, leaves: Leaves },
    /// Send what is held for `message` now, whatever became of its question.
    SendAllTheSame { message: MessageId },
    /// Take back what is held for `message`: it is as it was before I sent it.
    TakeBack { message: MessageId },
    /// Take back the last thing that I sent, and nothing older when that one left.
    TakeBackTheLast,
    /// Drop what I have for `message`, which was sent or may be. No other try is made, and one that is on its way may still
    /// send it.
    LetGo { message: MessageId },
}

/// What reaches the replies. All but the commands are the app's to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepliesInput {
    Command(ReplyCommand),
    /// What came of an [`RepliesEvent::Reply`].
    Answered {
        request: RequestNumber,
        outcome: Outcome,
    },
    /// My mailbox says this of the questions to me now. While that is not known, it is not said.
    Questions(Questions),
    /// My mailbox said something, and what it says of the questions was taken in before.
    MailboxHeard,
    /// Nobody says what is in my mailbox, until it is heard again.
    MailboxAway,
    /// What became of the question `message`, whose answer is [held because that is not known](Holds::NotKnown). Nobody
    /// says it yet: the messages of the radio would have to be searched for it, and a question that is a feature of its
    /// own says how it ended.
    Became {
        message: MessageId,
        became: Became,
    },
    /// The daemon said something after it could not be heard.
    DaemonHeard,
    /// The moment came that [`Replies::wakes_at`] named.
    TimePassed,
}

/// What came of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It was, and it is the answer that closed this question, if it closed one.
    Sent { closes: Option<MessageId> },
    /// The daemon says that it was not sent, and why. The same request will not be either.
    Refused { reason: String },
    /// Nobody was asked this time, or could read what was asked.
    NotAsked { reason: String },
    /// It may have been sent.
    NotKnown { reason: String },
    /// It was sent, and the daemon cannot read it any more. The same request never says more.
    Damaged { reason: String },
}

/// Whether what I sent is what it was sent as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Came {
    AsSent,
    /// The question was closed already, so mine is a later answer.
    AfterAnAnswer,
    /// It was on its way when I [let go](ReplyCommand::LetGo) of it.
    AfterILetGo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepliesEvent {
    /// This is all that I have now.
    Changed(Drafts),
    /// Ask the daemon to send this. What comes of it is taken in as [`RepliesInput::Answered`], always: one that the app
    /// gives up is [`Outcome::NotKnown`]. The same request may come again, and has to have the same ID then.
    Reply {
        request: RequestNumber,
        message: MessageId,
        body: MailText,
    },
    Sent {
        message: MessageId,
        came: Came,
    },
    /// I let go of this, which is nowhere else any more.
    LetGo {
        message: MessageId,
        body: MailText,
    },
    /// What I sent to `message` is there, and cannot be read any more.
    Damaged {
        message: MessageId,
        reason: String,
    },
    /// What I had held for `message` left, and was not sent. It is as it was before I sent it.
    NotSent {
        message: MessageId,
        reason: String,
    },
    /// What I had held for `message` is not sent, because this became of the question.
    Dropped {
        message: MessageId,
        body: MailText,
        became: Became,
    },
    /// I took back what I had held for `message`.
    TookBack {
        message: MessageId,
    },
    /// The last thing that I sent, which was to `message`, is not held any more. Nothing was taken back.
    TooLate {
        message: MessageId,
    },
}

/// What I have for each message in one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Replies {
    drafts: Drafts,
    questions: Questions,
    mailbox: Mailbox,
    /// What I sent, the last one at the end. Nothing older than one that is not held any more is among them, because no
    /// key takes that back.
    sent: Vec<MessageId>,
    /// When what is said of an answer that is held changes, or it leaves.
    counts_at: Option<Timestamp>,
    last_request: RequestNumber,
    /// The requests that were on their way when I let go of them.
    let_go: BTreeMap<RequestNumber, MessageId>,
}

impl Replies {
    pub fn drafts(&self) -> &Drafts {
        &self.drafts
    }

    /// When it has to be told that [time passed](RepliesInput::TimePassed), if it has to.
    pub fn wakes_at(&self) -> Option<Timestamp> {
        let drafts = self.drafts.0.values();
        let again_at = drafts.filter_map(|it| it.sending.as_ref()?.again_at);
        again_at.chain(self.counts_at).min()
    }

    pub fn handle(&mut self, input: RepliesInput, now: Timestamp) -> Vec<RepliesEvent> {
        let before = self.drafts.clone();
        let mut events: Vec<_> = match input {
            RepliesInput::Command(command) => self.command(command, now).into_iter().collect(),
            RepliesInput::Answered { request, outcome } => {
                self.answered(request, outcome, now).into_iter().collect()
            }
            RepliesInput::Questions(questions) => {
                self.questions = questions;
                Vec::new()
            }
            RepliesInput::MailboxHeard => {
                self.mailbox = Mailbox::Live { heard_at: now };
                Vec::new()
            }
            RepliesInput::MailboxAway => {
                self.mailbox = Mailbox::Away;
                Vec::new()
            }
            RepliesInput::Became { message, became } => {
                let draft = Arc::make_mut(&mut self.drafts.0).get_mut(&message);
                if let Some(held) = draft.and_then(|it| it.held.as_mut()) {
                    held.found(became);
                }
                Vec::new()
            }
            RepliesInput::DaemonHeard => self.sends_again(|_| true),
            RepliesInput::TimePassed => self.sends_again(|at| at <= now),
        };
        events.extend(self.settles_what_is_held(now));
        self.let_go_of_answered_options();
        let changed = (self.drafts != before).then(|| RepliesEvent::Changed(self.drafts.clone()));
        changed.into_iter().chain(events).collect()
    }

    fn command(&mut self, command: ReplyCommand, now: Timestamp) -> Option<RepliesEvent> {
        match command {
            ReplyCommand::Choose { message, option } => {
                self.edit(message, |draft| {
                    draft.option = option;
                    draft.went = None;
                });
            }
            ReplyCommand::Write { message, words } => {
                self.edit(message, |draft| draft.words = words);
            }
            ReplyCommand::Send { message, leaves } => {
                let draft = self.drafts.of(&message);
                draft.filter(|it| !it.is_closed() && !it.is_empty())?;
                match leaves {
                    Leaves::AtOnce => {
                        self.is_the_last(&message);
                        return self.send(message, leaves);
                    }
                    Leaves::AfterAWhile => self.hold(message, now),
                }
            }
            ReplyCommand::SendAllTheSame { message } => {
                self.drafts.of(&message)?.held.as_ref()?;
                return self.send(message, Leaves::AfterAWhile);
            }
            ReplyCommand::TakeBack { message } => return self.takes_back(message),
            ReplyCommand::TakeBackTheLast => {
                let message = self.sent.last()?.clone();
                let too_late = RepliesEvent::TooLate {
                    message: message.clone(),
                };
                return self.takes_back(message).or(Some(too_late));
            }
            ReplyCommand::LetGo { message } => return self.lets_go(message),
        }
        None
    }

    fn lets_go(&mut self, message: MessageId) -> Option<RepliesEvent> {
        let draft = self.drafts.of(&message);
        draft.filter(|it| it.can_be_let_go_of())?;
        let draft = Arc::make_mut(&mut self.drafts.0).remove(&message)?;
        let tries = matches!(draft.standing, Standing::MayBeSent { .. });
        // One that waits for its next try is not on its way.
        let on_its_way = draft.sending.as_ref().filter(|it| it.again_at.is_none());
        if let Some(sending) = on_its_way.filter(|_| tries) {
            self.let_go.insert(sending.request, message.clone());
        }
        let body = draft.body();
        Some(RepliesEvent::LetGo { message, body })
    }

    fn edit(&mut self, message: MessageId, edit: impl FnOnce(&mut Draft)) {
        let drafts = Arc::make_mut(&mut self.drafts.0);
        let mut draft = drafts.get(&message).cloned().unwrap_or_default();
        if draft.is_closed() {
            return;
        }
        let before = (draft.option.clone(), draft.words.clone());
        edit(&mut draft);
        if (&draft.option, &draft.words) != (&before.0, &before.1) {
            draft.standing = Standing::Writing;
        }
        // A line break alone is not lost while I write.
        match draft.option.is_none() && draft.words.is_empty() && draft.before.is_none() {
            true => drafts.remove(&message),
            false => drafts.insert(message, draft),
        };
    }

    fn hold(&mut self, message: MessageId, now: Timestamp) {
        if let Some(draft) = Arc::make_mut(&mut self.drafts.0).get_mut(&message) {
            let held = Held::since(now);
            draft.standing = Standing::Held(Holds::Until(held.leaves_at()));
            draft.held = Some(held);
            self.is_the_last(&message);
        }
    }

    fn is_the_last(&mut self, message: &MessageId) {
        self.sent.retain(|it| it != message);
        self.sent.push(message.clone());
    }

    fn takes_back(&mut self, message: MessageId) -> Option<RepliesEvent> {
        let draft = Arc::make_mut(&mut self.drafts.0).get_mut(&message)?;
        draft.held.take()?;
        draft.standing = Standing::Writing;
        self.sent.retain(|it| *it != message);
        Some(RepliesEvent::TookBack { message })
    }

    /// `message` is not held, so no key takes back what I sent before it either.
    fn is_not_held_any_more(&mut self, message: &MessageId) {
        // One that is not among them came before one that left.
        if let Some(at) = self.sent.iter().position(|it| it == message) {
            self.sent.drain(..at);
        }
    }

    /// Sends, keeps or drops each answer that is held, the one that I gave first before the others.
    fn settles_what_is_held(&mut self, now: Timestamp) -> Vec<RepliesEvent> {
        self.counts_at = None;
        self.mailbox = self.mailbox.at(now);
        let drafts = self.drafts.0.iter();
        let held = drafts.filter_map(|(id, it)| Some((it.held.as_ref()?.leaves_at(), id.clone())));
        let mut held: Vec<_> = held.collect();
        held.sort();
        let mut events = Vec::new();
        for (_, message) in held {
            events.extend(self.settles(message, now));
        }
        events
    }

    fn settles(&mut self, message: MessageId, now: Timestamp) -> Option<RepliesEvent> {
        let drafts = Arc::make_mut(&mut self.drafts.0);
        let draft = drafts.get_mut(&message)?;
        let mut held = draft.held.take()?;
        let fate = held.fate(&message, draft, &self.questions, self.mailbox, now);
        draft.held = Some(held);
        match fate {
            Fate::Stays(holds) => {
                if let Holds::Until(at) = holds {
                    let counts_at = at - whole_seconds_below(at - now);
                    let earlier = self.counts_at.filter(|it| *it < counts_at);
                    self.counts_at = Some(earlier.unwrap_or(counts_at));
                }
                draft.standing = Standing::Held(holds);
                None
            }
            Fate::Leaves => self.send(message, Leaves::AfterAWhile),
            Fate::Goes(became) => {
                let body = drafts.remove(&message)?.body();
                if let Became::Replaced { by } = &became {
                    drafts.entry(by.clone()).or_default().before = Some(body.clone());
                }
                self.is_not_held_any_more(&message);
                Some(RepliesEvent::Dropped {
                    message,
                    body,
                    became,
                })
            }
        }
    }

    fn send(&mut self, message: MessageId, left: Leaves) -> Option<RepliesEvent> {
        let waited = self.questions.waits(&message);
        self.is_not_held_any_more(&message);
        let draft = Arc::make_mut(&mut self.drafts.0).get_mut(&message)?;
        self.last_request.0 += 1;
        let request = self.last_request;
        let body = draft.body();
        draft.standing = Standing::Sending;
        draft.held = None;
        draft.sending = Some(Sending {
            request,
            body: body.clone(),
            waited,
            left,
            again_at: None,
        });
        Some(RepliesEvent::Reply {
            request,
            message,
            body,
        })
    }

    /// An answer to a request that is known to be done says nothing.
    fn answered(
        &mut self,
        request: RequestNumber,
        outcome: Outcome,
        now: Timestamp,
    ) -> Option<RepliesEvent> {
        if let Some(message) = self.let_go.remove(&request) {
            let came = Came::AfterILetGo;
            let is_sent = matches!(outcome, Outcome::Sent { .. } | Outcome::Damaged { .. });
            return is_sent.then_some(RepliesEvent::Sent { message, came });
        }
        let drafts = Arc::make_mut(&mut self.drafts.0);
        let is_it = |draft: &Draft| {
            draft
                .sending
                .as_ref()
                .is_some_and(|it| it.request == request)
        };
        let (message, draft) = drafts.iter_mut().find(|(_, draft)| is_it(draft))?;
        let may_be_sent = matches!(draft.standing, Standing::MayBeSent { .. });
        match outcome {
            Outcome::Sent { closes } => {
                let message = message.clone();
                let sending = drafts.remove(&message)?.sending?;
                let came = match (sending.waited, closes) {
                    (true, None) => Came::AfterAnAnswer,
                    (true, Some(_)) | (false, _) => Came::AsSent,
                };
                return Some(RepliesEvent::Sent { message, came });
            }
            // An earlier try may have sent it, and only the daemon knows.
            Outcome::NotAsked { .. } if may_be_sent => {}
            Outcome::Refused { reason } | Outcome::NotAsked { reason } => {
                let left = draft.sending.take()?.left;
                draft.standing = Standing::NotSent {
                    reason: reason.clone(),
                };
                let message = message.clone();
                self.sent.retain(|it| *it != message);
                return match left {
                    Leaves::AtOnce => None,
                    Leaves::AfterAWhile => Some(RepliesEvent::NotSent { message, reason }),
                };
            }
            Outcome::NotKnown { reason } => draft.standing = Standing::MayBeSent { reason },
            Outcome::Damaged { reason } => {
                draft.sending = None;
                draft.standing = Standing::Damaged {
                    reason: reason.clone(),
                };
                let message = message.clone();
                return Some(RepliesEvent::Damaged { message, reason });
            }
        }
        if let Some(sending) = &mut draft.sending {
            sending.again_at = Some(now + ASKS_AGAIN_AFTER);
        }
        None
    }

    fn sends_again(&mut self, is_due: impl Fn(Timestamp) -> bool) -> Vec<RepliesEvent> {
        let drafts = Arc::make_mut(&mut self.drafts.0).iter_mut();
        let again = drafts.filter_map(|(message, draft)| {
            let sending = draft.sending.as_mut()?;
            sending.again_at.take_if(|at| is_due(*at))?;
            Some(RepliesEvent::Reply {
                request: sending.request,
                message: message.clone(),
                body: sending.body.clone(),
            })
        });
        again.collect()
    }

    /// An option answers a question, and nothing once somebody else did. What I wrote is still a reply. What I said to an
    /// earlier question is of use only while the one that stands for it can be answered.
    fn let_go_of_answered_options(&mut self) {
        let is_over = |message: &MessageId, draft: &Draft| {
            let is_about_a_question = draft.option.is_some() || draft.before.is_some();
            is_about_a_question && !draft.is_closed() && !self.questions.takes_an_option(message)
        };
        if self.drafts.0.iter().any(|(it, draft)| is_over(it, draft)) {
            Arc::make_mut(&mut self.drafts.0).retain(|message, draft| {
                if is_over(message, draft) {
                    draft.went = draft.option.take().or(draft.went.take());
                    draft.before = None;
                }
                !draft.is_empty() || draft.is_closed() || draft.before.is_some()
            });
        }
    }
}

/// The most whole seconds that are less than `left`, which is more than none.
pub(crate) fn whole_seconds_below(left: TimeDelta) -> TimeDelta {
    TimeDelta::seconds((left.num_milliseconds() - 1).max(0) / 1000)
}
