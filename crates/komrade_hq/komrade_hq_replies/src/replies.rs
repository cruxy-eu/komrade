//! The state: what I have for each message, and the requests that are not known to be done.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use chrono::TimeDelta;
use komrade_hq_shell::Timestamp;
use komrade_kernel::MessageId;
use komrade_walkie_talkie_api::MailText;

use crate::draft::{ChosenOption, Draft, Drafts, RequestNumber, Sending, Standing};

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
    Send { message: MessageId },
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
    /// These messages wait for me now, and no other. While that is not known, it is not said.
    Waits(BTreeSet<MessageId>),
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
}

/// What I have for each message in one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Replies {
    drafts: Drafts,
    waits: BTreeSet<MessageId>,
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
        drafts.filter_map(|it| it.sending.as_ref()?.again_at).min()
    }

    pub fn handle(&mut self, input: RepliesInput, now: Timestamp) -> Vec<RepliesEvent> {
        let before = self.drafts.clone();
        let events = match input {
            RepliesInput::Command(command) => self.command(command).into_iter().collect(),
            RepliesInput::Answered { request, outcome } => {
                self.answered(request, outcome, now).into_iter().collect()
            }
            RepliesInput::Waits(waits) => {
                self.waits = waits;
                Vec::new()
            }
            RepliesInput::DaemonHeard => self.sends_again(|_| true),
            RepliesInput::TimePassed => self.sends_again(|at| at <= now),
        };
        self.let_go_of_answered_options();
        let changed = (self.drafts != before).then(|| RepliesEvent::Changed(self.drafts.clone()));
        changed.into_iter().chain(events).collect()
    }

    fn command(&mut self, command: ReplyCommand) -> Option<RepliesEvent> {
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
            ReplyCommand::Send { message } => return self.send(message),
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
        match draft.option.is_none() && draft.words.is_empty() {
            true => drafts.remove(&message),
            false => drafts.insert(message, draft),
        };
    }

    fn send(&mut self, message: MessageId) -> Option<RepliesEvent> {
        let waited = self.waits.contains(&message);
        let drafts = Arc::make_mut(&mut self.drafts.0);
        let draft = drafts.get_mut(&message)?;
        if draft.is_closed() || draft.is_empty() {
            return None;
        }
        self.last_request.0 += 1;
        let request = self.last_request;
        let body = draft.body();
        draft.standing = Standing::Sending;
        draft.sending = Some(Sending {
            request,
            body: body.clone(),
            waited,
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
                draft.sending = None;
                draft.standing = Standing::NotSent { reason };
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

    /// An option answers a question, and nothing once somebody else did. What I wrote is still a reply.
    fn let_go_of_answered_options(&mut self) {
        let is_over = |message: &MessageId, draft: &Draft| {
            draft.option.is_some() && !draft.is_closed() && !self.waits.contains(message)
        };
        if self.drafts.0.iter().any(|(it, draft)| is_over(it, draft)) {
            Arc::make_mut(&mut self.drafts.0).retain(|message, draft| {
                if is_over(message, draft) {
                    draft.went = draft.option.take();
                }
                !draft.is_empty() || draft.is_closed()
            });
        }
    }
}
