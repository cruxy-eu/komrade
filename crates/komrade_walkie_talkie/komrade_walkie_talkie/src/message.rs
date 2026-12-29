//! A message, and the safehouse of those that answer one another.

use std::collections::BTreeMap;
use std::fmt;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MessageId, SafehouseId, SessionId, WorkspaceAddress};

use crate::asks::{Asks, Undoing};
use crate::text::{Body, RequestId, Subject};

/// What kind of message it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// Something the recipient should know.
    Note,
    /// Something the sender needs answered.
    Question {
        asks: Box<Asks>,
        /// The question of theirs that it takes the place of, which it closes.
        instead_of: Option<MessageId>,
    },
    /// The sender says of a question of theirs that they wait for its answer no more, which closes it. The body is why, or
    /// what they went on with.
    Settled { how: Settled },
    /// The answer to a question of somebody else, or to an escalation of theirs.
    Answer { comes: Comes },
    /// Something is wrong, and the recipient must act.
    Escalation,
}

/// Why nobody waits for the answer to a question any more, as its asker says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    /// It does not matter any more.
    TakenBack,
    /// They did something without an answer.
    WentOn {
        /// The number of the answer that they took, of those that their question gives to choose from.
        took: Option<usize>,
    },
}

/// The kind of a message, without what is said next to its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BareKind {
    Note,
    Question,
    TakenBack,
    WentOn,
    Answer,
    Escalation,
}

impl From<&Kind> for BareKind {
    fn from(kind: &Kind) -> Self {
        match kind {
            Kind::Note => Self::Note,
            Kind::Question { .. } => Self::Question,
            Kind::Settled { how } => match how {
                Settled::TakenBack => Self::TakenBack,
                Settled::WentOn { .. } => Self::WentOn,
            },
            Kind::Answer { .. } => Self::Answer,
            Kind::Escalation => Self::Escalation,
        }
    }
}

/// Where an answer stands among those to one message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comes {
    /// It closes what it answers.
    First,
    /// Something closed that before: another answer, or whoever asked.
    Later,
}

/// What a message can be that its sender writes as they like. An [answer](Safehouse::answer) is not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Says {
    Note,
    Question { asks: Box<Asks> },
    Escalation,
}

impl From<Says> for Kind {
    fn from(says: Says) -> Self {
        match says {
            Says::Note => Self::Note,
            Says::Question { asks } => Self::Question {
                asks,
                instead_of: None,
            },
            Says::Escalation => Self::Escalation,
        }
    }
}

/// Who wrote a message. It is kept with it, because who an address is may change later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Writer {
    Me,
    /// The agent of a session, which stays the same one when its address changes.
    Session {
        id: SessionId,
    },
}

/// Whose a mailbox is. Who has an address changes: a session is renamed, and the next one gets its name. Whoever holds
/// mail stays the same one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Holder {
    Me,
    Session {
        id: SessionId,
    },
    /// Its main session reads its mail, and writes as itself.
    Workspace {
        address: WorkspaceAddress,
        /// Another one may have the address once it is gone. None when its record does not say.
        placed_at: Option<DateTime<Utc>>,
    },
}

impl From<&Writer> for Holder {
    fn from(writer: &Writer) -> Self {
        match writer {
            Writer::Me => Self::Me,
            Writer::Session { id } => Self::Session { id: id.clone() },
        }
    }
}

impl fmt::Display for Holder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Me => f.write_str("the user"),
            Self::Session { id } => write!(f, "the session `{id}`"),
            Self::Workspace { address, .. } => write!(f, "the workspace `{address}`"),
        }
    }
}

/// One thing that one address says to another. It never changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: MessageId,
    pub safehouse: SafehouseId,
    pub from: Address,
    pub by: Writer,
    /// What its recipient was called when it was sent.
    pub to: Address,
    /// Whose mailbox it went to.
    pub holder: Holder,
    /// Whom its sender wrote it to, as they typed it: a short form can mean somebody else later. None in a reply, which
    /// goes to whoever is at the other end of what it replies to.
    pub typed_to: Option<String>,
    pub kind: Kind,
    /// In the words of whoever wrote the message. None in a reply: what its safehouse is about, somebody else may have
    /// said.
    pub subject: Option<Subject>,
    pub body: Body,
    pub in_reply_to: Option<MessageId>,
    /// What its sender calls the request that sent it.
    pub request: RequestId,
    pub sent_at: DateTime<Utc>,
}

/// A message but for what its [`Safehouse`] says of it: where it stands, what it is about, and what kind it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub id: MessageId,
    pub from: Address,
    pub by: Writer,
    pub to: Address,
    pub holder: Holder,
    pub typed_to: Option<String>,
    pub body: Body,
    pub request: RequestId,
    pub sent_at: DateTime<Utc>,
}

impl Draft {
    fn into_message(
        self,
        safehouse: SafehouseId,
        in_reply_to: Option<MessageId>,
        kind: Kind,
        subject: Option<Subject>,
    ) -> Message {
        Message {
            id: self.id,
            safehouse,
            from: self.from,
            by: self.by,
            to: self.to,
            holder: self.holder,
            typed_to: self.typed_to,
            kind,
            subject,
            body: self.body,
            in_reply_to,
            request: self.request,
            sent_at: self.sent_at,
        }
    }
}

/// What a list or a window says of a message: all but what it says at length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageSummary {
    pub id: MessageId,
    pub safehouse: SafehouseId,
    pub from: Address,
    pub by: Writer,
    pub kind: BareKind,
    /// As in a [`Message`].
    pub subject: Option<Subject>,
    pub sent_at: DateTime<Utc>,
}

impl From<&Message> for MessageSummary {
    fn from(message: &Message) -> Self {
        Self {
            id: message.id.clone(),
            safehouse: message.safehouse.clone(),
            from: message.from.clone(),
            by: message.by.clone(),
            kind: BareKind::from(&message.kind),
            subject: message.subject.clone(),
            sent_at: message.sent_at,
        }
    }
}

impl Message {
    /// Who wrote what this answers. Nothing when it is no answer.
    pub fn asked_by(&self) -> Option<&Address> {
        // An answer goes to whoever waits for it.
        matches!(self.kind, Kind::Answer { .. }).then_some(&self.to)
    }

    /// The question or the escalation that it closes: nobody waits for an answer to that any more.
    pub fn closes(&self) -> Option<&MessageId> {
        match &self.kind {
            Kind::Answer {
                comes: Comes::First,
            }
            | Kind::Settled { .. } => self.in_reply_to.as_ref(),
            Kind::Question { instead_of, .. } => instead_of.as_ref(),
            Kind::Note
            | Kind::Answer {
                comes: Comes::Later,
            }
            | Kind::Escalation => None,
        }
    }

    /// The question that it says is settled.
    pub fn settles(&self) -> Option<&MessageId> {
        self.closes()
            .filter(|_| matches!(self.kind, Kind::Settled { .. }))
    }

    /// Whether `holder` sent or received it, whatever they were called then.
    pub fn concerns(&self, holder: &Holder) -> bool {
        Holder::from(&self.by) == *holder || self.holder == *holder
    }
}

/// Who reads mail, and so which messages are there for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reader {
    /// I read everything that this daemon keeps.
    Everything,
    /// The messages that one of these sent or received: a session, and the workspace whose main session it is.
    These(Vec<Holder>),
}

impl Reader {
    pub fn sees(&self, message: &Message) -> bool {
        self.sees_mail_of(&[Holder::from(&message.by), message.holder.clone()])
    }

    /// Whether they see a message of which `ends` are its writer and its holder: those of the two that are known, when it
    /// is damaged.
    pub fn sees_mail_of(&self, ends: &[Holder]) -> bool {
        match self {
            Self::Everything => true,
            Self::These(holders) => holders.iter().any(|it| ends.contains(it)),
        }
    }
}

/// A thread: the messages that answer one another, in the order in which they were kept.
///
/// It has at least one, and each later one answers an earlier one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Safehouse {
    first: Message,
    later: Vec<Message>,
}

/// Why some messages are no [`Safehouse`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SafehouseError {
    #[error("a safehouse has a message")]
    Empty,
    #[error(
        "the first message of a safehouse opens it with a subject and answers none, and `{message}` does not"
    )]
    NotOpened { message: MessageId },
    #[error("`{message}` is in the safehouse `{safehouse}`")]
    InAnother {
        message: MessageId,
        safehouse: SafehouseId,
    },
    #[error("`{message}` is there twice")]
    Twice { message: MessageId },
    #[error("`{message}` answers no message before it")]
    AnswersNone { message: MessageId },
    #[error(
        "`{message}` is an answer to what is neither a question nor an escalation of somebody else"
    )]
    WantsNoAnswer { message: MessageId },
    #[error("`{message}` is not where it says that it is among the answers to one message")]
    AnswerMisplaced { message: MessageId },
    /// It would be taken for words of whoever answered.
    #[error("`{message}` is an answer, and has a subject")]
    AnswerWithSubject { message: MessageId },
    #[error("`{message}` closes what is no open question of whoever wrote it")]
    ClosesNoQuestion { message: MessageId },
    #[error("`{message}` says that a question is settled, and has a subject")]
    SettledWithSubject { message: MessageId },
    #[error("`{message}` goes on without an answer to what is final, or asks it as if it were not")]
    PassesFinal { message: MessageId },
    #[error("`{message}` went on with an answer that the question does not give")]
    TookNoAnswer { message: MessageId },
}

/// Why nobody can settle a question or ask another one in its place.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotClosedError {
    #[error("`{message}` is no question of theirs")]
    NotTheirQuestion { message: MessageId },
    #[error("`{question}` was answered with `{answer}`")]
    Answered {
        question: MessageId,
        answer: MessageId,
    },
    /// They took it back, went on without its answer or asked another one in its place.
    #[error("whoever asked `{question}` closed it with `{by}`")]
    Closed { question: MessageId, by: MessageId },
    #[error("`{question}` says that the decision is final, so nobody goes on without its answer")]
    IsFinal { question: MessageId },
    #[error("`{question}` says that the decision is final, and what takes its place does not")]
    StaysFinal { question: MessageId },
    #[error(
        "`{question}` gives {given} answers to choose from, and none of them is number {answer}"
    )]
    NoSuchAnswer {
        question: MessageId,
        answer: usize,
        given: usize,
    },
}

/// Why a message cannot go on in a [`Safehouse`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{message}` is not in the safehouse `{safehouse}`")]
pub struct NotInSafehouse {
    pub message: MessageId,
    pub safehouse: SafehouseId,
}

impl Safehouse {
    /// The first message of a new safehouse.
    pub fn open(draft: Draft, says: Says, subject: Subject) -> Message {
        let safehouse = SafehouseId::opened_by(&draft.id);
        draft.into_message(safehouse, None, says.into(), Some(subject))
    }

    /// One more message in this one, after the message `last`, about whatever its sender likes.
    ///
    /// # Errors
    ///
    /// [`NotInSafehouse`] when `last` is not in it.
    pub fn go_on(
        &self,
        last: &MessageId,
        draft: Draft,
        says: Says,
        subject: Subject,
    ) -> Result<Message, NotInSafehouse> {
        self.holds(last)?;
        let after = Some(last.clone());
        Ok(draft.into_message(self.id().clone(), after, says.into(), Some(subject)))
    }

    /// The reply to `message`: the answer when that is a question or an escalation of somebody else, and a note otherwise. It has no
    /// subject, so nothing that somebody else wrote is said by whoever replies.
    ///
    /// # Errors
    ///
    /// [`NotInSafehouse`] when `message` is not in it.
    pub fn answer(&self, message: &MessageId, draft: Draft) -> Result<Message, NotInSafehouse> {
        let replied_to = self.holds(message)?;
        let kind = if wants_answer_of(replied_to, &draft.by) {
            let comes = next_answer(self.messages(), message);
            Kind::Answer { comes }
        } else {
            Kind::Note
        };
        Ok(draft.into_message(self.id().clone(), Some(message.clone()), kind, None))
    }

    /// The message by which whoever asked `question` settles it. It has no subject, as an answer has none.
    ///
    /// # Errors
    ///
    /// [`NotClosedError`] when it is no open question of theirs, when they go on without the answer to something final, or
    /// with one that the question does not give.
    pub fn settle(
        &self,
        question: &MessageId,
        draft: Draft,
        how: Settled,
    ) -> Result<Message, NotClosedError> {
        let asked = self.open_question_of(&draft.by, question)?;
        let (safehouse, kind) = (self.id().clone(), Kind::Settled { how });
        if passes_final(asked, &kind) {
            let question = question.clone();
            return Err(NotClosedError::IsFinal { question });
        }
        if let Some((answer, given)) = not_given(asked, &kind) {
            return Err(NotClosedError::NoSuchAnswer {
                question: question.clone(),
                answer,
                given,
            });
        }
        Ok(draft.into_message(safehouse, Some(question.clone()), kind, None))
    }

    /// Another question of whoever asked `question`, in its place.
    ///
    /// # Errors
    ///
    /// [`NotClosedError`] when it is no open question of theirs, or when that is final and this one does not say so.
    pub fn ask_instead(
        &self,
        question: &MessageId,
        draft: Draft,
        asks: Box<Asks>,
        subject: Subject,
    ) -> Result<Message, NotClosedError> {
        let asked = self.open_question_of(&draft.by, question)?;
        let kind = Kind::Question {
            asks,
            instead_of: Some(question.clone()),
        };
        if passes_final(asked, &kind) {
            let question = question.clone();
            return Err(NotClosedError::StaysFinal { question });
        }
        let safehouse = self.id().clone();
        Ok(draft.into_message(safehouse, Some(question.clone()), kind, Some(subject)))
    }

    /// The question `id` of `writer`, while nothing closed it.
    ///
    /// # Errors
    ///
    /// [`NotClosedError`] says what closed it, or that it is none of theirs.
    pub fn open_question_of(
        &self,
        writer: &Writer,
        id: &MessageId,
    ) -> Result<&Message, NotClosedError> {
        let question = self.message(id).filter(|it| is_question_of(it, writer));
        let question = question.ok_or_else(|| NotClosedError::NotTheirQuestion {
            message: id.clone(),
        })?;
        let Some(closed) = closed_by(self.messages(), id) else {
            return Ok(question);
        };
        let (question, by) = (id.clone(), closed.id.clone());
        Err(match closed.kind {
            Kind::Answer { .. } => NotClosedError::Answered {
                question,
                answer: by,
            },
            _ => NotClosedError::Closed { question, by },
        })
    }

    /// What says that whoever asked went on without the answer that a reply of `writer` to `message` is, whether they reply
    /// to the question or to that.
    pub(crate) fn went_on_without(&self, message: &Message, writer: &Writer) -> Option<&Message> {
        let says_so =
            |it: &&Message| it.by != *writer && BareKind::from(&it.kind) == BareKind::WentOn;
        let mut said = self.messages().filter(says_so);
        said.find(|it| it.id == message.id || it.closes() == Some(&message.id))
    }

    fn holds(&self, message: &MessageId) -> Result<&Message, NotInSafehouse> {
        self.message(message).ok_or_else(|| NotInSafehouse {
            message: message.clone(),
            safehouse: self.id().clone(),
        })
    }

    /// The message `id`, when it is in this one.
    pub fn message(&self, id: &MessageId) -> Option<&Message> {
        self.messages().find(|it| it.id == *id)
    }

    pub fn new(messages: Vec<Message>) -> Result<Self, SafehouseError> {
        let mut messages = messages.into_iter();
        let first = messages.next().ok_or(SafehouseError::Empty)?;
        if first.in_reply_to.is_some()
            || first.subject.is_none()
            || matches!(first.kind, Kind::Answer { .. } | Kind::Settled { .. })
            || first.closes().is_some()
            || first.safehouse != SafehouseId::opened_by(&first.id)
        {
            return Err(SafehouseError::NotOpened { message: first.id });
        }
        let mut before = BTreeMap::from([(&first.id, &first)]);
        let later: Vec<_> = messages.collect();
        for (at, message) in later.iter().enumerate() {
            let id = message.id.clone();
            if message.safehouse != first.safehouse {
                return Err(SafehouseError::InAnother {
                    message: id,
                    safehouse: message.safehouse.clone(),
                });
            }
            let answered = message.in_reply_to.as_ref().and_then(|it| before.get(it));
            let Some(answered) = answered else {
                return Err(SafehouseError::AnswersNone { message: id });
            };
            if let Kind::Answer { comes } = message.kind {
                if !wants_answer_of(answered, &message.by) {
                    return Err(SafehouseError::WantsNoAnswer { message: id });
                }
                if comes != next_answer(&later[..at], &answered.id) {
                    return Err(SafehouseError::AnswerMisplaced { message: id });
                }
                if message.subject.is_some() {
                    return Err(SafehouseError::AnswerWithSubject { message: id });
                }
            }
            // An answer that closes something was looked at above.
            let settles = matches!(message.kind, Kind::Settled { .. });
            let closes = message.closes().filter(|_| message.asked_by().is_none());
            if settles || closes.is_some() {
                let is_theirs = is_question_of(answered, &message.by)
                    && closes == Some(&answered.id)
                    && message.holder == answered.holder;
                if !is_theirs || closed_by(&later[..at], &answered.id).is_some() {
                    return Err(SafehouseError::ClosesNoQuestion { message: id });
                }
                if passes_final(answered, &message.kind) {
                    return Err(SafehouseError::PassesFinal { message: id });
                }
                if not_given(answered, &message.kind).is_some() {
                    return Err(SafehouseError::TookNoAnswer { message: id });
                }
            }
            if settles && message.subject.is_some() {
                return Err(SafehouseError::SettledWithSubject { message: id });
            }
            if before.insert(&message.id, message).is_some() {
                return Err(SafehouseError::Twice { message: id });
            }
        }
        Ok(Self { first, later })
    }

    pub fn id(&self) -> &SafehouseId {
        &self.first.safehouse
    }

    pub fn messages(&self) -> impl DoubleEndedIterator<Item = &Message> {
        std::iter::once(&self.first).chain(&self.later)
    }

    /// How many messages it has.
    pub fn count(&self) -> usize {
        1 + self.later.len()
    }
}

/// Where one more answer to `answered` stands, after `messages`.
fn next_answer<'a>(messages: impl IntoIterator<Item = &'a Message>, answered: &MessageId) -> Comes {
    match closed_by(messages, answered) {
        Some(_) => Comes::Later,
        None => Comes::First,
    }
}

/// The one of `messages` that closed `asked`.
pub(crate) fn closed_by<'a>(
    messages: impl IntoIterator<Item = &'a Message>,
    asked: &MessageId,
) -> Option<&'a Message> {
    messages.into_iter().find(|it| it.closes() == Some(asked))
}

fn is_question_of(message: &Message, writer: &Writer) -> bool {
    matches!(message.kind, Kind::Question { .. }) && message.by == *writer
}

/// Whether what closes `question` passes over that it is final: its asker waits for the answer or takes it back, and one
/// that takes its place is final too.
fn passes_final(question: &Message, closes: &Kind) -> bool {
    let is_final = |kind: &Kind| match kind {
        Kind::Question { asks, .. } => asks.undoing() == Some(Undoing::Final),
        _ => false,
    };
    is_final(&question.kind)
        && match closes {
            Kind::Settled {
                how: Settled::WentOn { .. },
            } => true,
            Kind::Question { .. } => !is_final(closes),
            _ => false,
        }
}

/// The number of the answer that `closes` went on with, and how many `question` gives, when it is none of those.
fn not_given(question: &Message, closes: &Kind) -> Option<(usize, usize)> {
    let Kind::Settled {
        how: Settled::WentOn { took: Some(answer) },
    } = closes
    else {
        return None;
    };
    let given = match &question.kind {
        Kind::Question { asks, .. } => asks.choices().map_or(0, |it| it.iter().count()),
        _ => 0,
    };
    (!(1..=given).contains(answer)).then_some((*answer, given))
}

/// Whether a reply of `writer` to `message` is its answer: whoever asked something, or cannot go on until somebody acts,
/// waits for one. Nobody answers themselves.
pub(crate) fn wants_answer_of(message: &Message, writer: &Writer) -> bool {
    let waits = match message.kind {
        Kind::Question { .. } | Kind::Escalation => true,
        Kind::Note | Kind::Settled { .. } | Kind::Answer { .. } => false,
    };
    waits && message.by != *writer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(number: u64, answers: Option<u64>) -> Message {
        let id = |number: u64| -> MessageId { format!("msg-7f3a9c-{number}").parse().unwrap() };
        Message {
            id: id(number),
            safehouse: "sh-7f3a9c-1".parse().unwrap(),
            from: "tom".parse().unwrap(),
            by: Writer::Me,
            to: "claude@kp/main".parse().unwrap(),
            holder: Holder::Session {
                id: "c3d4e5f6".into(),
            },
            typed_to: Some("claude@main".to_owned()),
            kind: Kind::Note,
            subject: Some(Subject::new("The port").unwrap()),
            body: Body::default(),
            in_reply_to: answers.map(id),
            request: RequestId::new("r-00000001").unwrap(),
            sent_at: DateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn each_later_message_answers_one_before_it() {
        let safehouse = Safehouse::new(vec![
            message(1, None),
            message(2, Some(1)),
            message(5, Some(1)),
        ]);
        assert_eq!(safehouse.unwrap().count(), 3);

        let id = |number: u64| message(number, None).id;
        let refused = [
            (vec![], SafehouseError::Empty),
            (
                vec![message(1, Some(1))],
                SafehouseError::NotOpened { message: id(1) },
            ),
            (
                vec![message(2, None)],
                SafehouseError::NotOpened { message: id(2) },
            ),
            (
                vec![message(1, None), message(2, None)],
                SafehouseError::AnswersNone { message: id(2) },
            ),
            (
                vec![message(1, None), message(2, Some(3)), message(3, Some(1))],
                SafehouseError::AnswersNone { message: id(2) },
            ),
            (
                vec![message(1, None), message(2, Some(1)), message(2, Some(1))],
                SafehouseError::Twice { message: id(2) },
            ),
        ];
        for (messages, error) in refused {
            assert_eq!(Safehouse::new(messages), Err(error));
        }
    }

    fn draft(number: u64, by: Writer) -> Draft {
        let message = message(number, None);
        Draft {
            id: message.id,
            from: message.from,
            by,
            to: message.to,
            holder: message.holder,
            typed_to: None,
            body: Body::new("On main.").unwrap(),
            request: message.request,
            sent_at: message.sent_at,
        }
    }

    #[test]
    fn whatever_a_safehouse_makes_is_a_message_of_it() {
        let agent = || Writer::Session {
            id: "a1b2c3d4".into(),
        };
        let subject = |text: &str| Subject::new(text).unwrap();
        let question = Says::Question {
            asks: Box::default(),
        };
        let id = |number: u64| message(number, None).id;

        let first = Safehouse::open(draft(1, Writer::Me), question, subject("Which base?"));
        let mut messages = vec![first];
        let mut grow = |number, by, replied_to: Option<u64>| {
            let safehouse = Safehouse::new(messages.clone()).unwrap();
            let made = match replied_to {
                Some(replied_to) => safehouse.answer(&id(replied_to), draft(number, by)),
                None => safehouse.go_on(&id(1), draft(number, by), Says::Note, subject("The port")),
            };
            let made = made.unwrap();
            messages.push(made.clone());
            Safehouse::new(messages.clone()).unwrap();
            (made.kind, made.subject)
        };

        let answer = |comes| (Kind::Answer { comes }, None);
        assert_eq!(
            grow(2, Writer::Me, Some(1)),
            (Kind::Note, None),
            "nobody answers themselves"
        );
        assert_eq!(
            grow(3, agent(), None),
            (Kind::Note, Some(subject("The port")))
        );
        assert_eq!(grow(4, agent(), Some(1)), answer(Comes::First));
        assert_eq!(grow(5, agent(), Some(1)), answer(Comes::Later));
        assert_eq!(
            grow(6, Writer::Me, Some(4)),
            (Kind::Note, None),
            "an answer is no question"
        );
        let safehouse = Safehouse::new(messages).unwrap();
        assert_eq!(
            safehouse.answer(&id(9), draft(7, agent())),
            Err(NotInSafehouse {
                message: id(9),
                safehouse: "sh-7f3a9c-1".parse().unwrap(),
            })
        );
    }

    #[test]
    fn an_answer_to_what_wants_none_is_refused() {
        let answer = Message {
            kind: Kind::Answer {
                comes: Comes::First,
            },
            subject: None,
            ..message(2, Some(1))
        };

        assert_eq!(
            Safehouse::new(vec![message(1, None), answer.clone()]),
            Err(SafehouseError::WantsNoAnswer {
                message: answer.id.clone()
            })
        );
        let escalation = |by| Message {
            kind: Kind::Escalation,
            by,
            ..message(1, None)
        };
        let answered = |by| Safehouse::new(vec![escalation(by), answer.clone()]);
        let agent = Writer::Session {
            id: "a1b2c3d4".into(),
        };
        assert_eq!(answered(agent).map(|it| it.count()), Ok(2));
        assert_eq!(
            answered(Writer::Me),
            Err(SafehouseError::WantsNoAnswer { message: answer.id }),
            "nobody answers themselves"
        );
    }

    #[test]
    fn one_answer_to_a_question_is_the_first_and_every_later_one_says_so() {
        let agent = Writer::Session {
            id: "a1b2c3d4".into(),
        };
        let question = |number, answers| Message {
            kind: Kind::Question {
                asks: Box::default(),
                instead_of: None,
            },
            ..message(number, answers)
        };
        let answer = |number, to, comes| Message {
            kind: Kind::Answer { comes },
            by: agent.clone(),
            subject: None,
            ..message(number, Some(to))
        };
        use Comes::{First, Later};
        let of = |answers: Vec<Message>| {
            let mut messages = vec![question(1, None), question(2, Some(1))];
            messages.extend(answers);
            Safehouse::new(messages).map(|it| it.count())
        };
        let misplaced = |number| {
            let message = message(number, None).id;
            Err(SafehouseError::AnswerMisplaced { message })
        };

        let each_its_first = vec![
            answer(3, 1, First),
            answer(4, 2, First),
            answer(5, 1, Later),
        ];
        assert_eq!(of(each_its_first), Ok(5));
        assert_eq!(
            of(vec![answer(3, 1, First), answer(4, 1, First)]),
            misplaced(4)
        );
        assert_eq!(of(vec![answer(3, 1, Later)]), misplaced(3));
        assert_eq!(
            of(vec![answer(3, 1, First), answer(4, 2, Later)]),
            misplaced(4)
        );
        let with_subject = Message {
            subject: message(1, None).subject,
            ..answer(3, 1, First)
        };
        let message = with_subject.id.clone();
        assert_eq!(
            of(vec![with_subject]),
            Err(SafehouseError::AnswerWithSubject { message })
        );
    }

    #[test]
    fn what_closes_a_question_is_of_its_asker_and_comes_while_it_is_open() {
        let agent = Writer::Session {
            id: "a1b2c3d4".into(),
        };
        let question = |number, instead_of: Option<u64>| Message {
            kind: Kind::Question {
                asks: Box::default(),
                instead_of: instead_of.map(|it| message(it, None).id),
            },
            ..message(number, instead_of)
        };
        let settled = |number, to| Message {
            kind: Kind::Settled {
                how: Settled::TakenBack,
            },
            subject: None,
            ..message(number, Some(to))
        };
        let answer = |number, to, comes| Message {
            kind: Kind::Answer { comes },
            by: agent.clone(),
            subject: None,
            ..message(number, Some(to))
        };
        let of = |later: Vec<Message>| {
            let messages = [question(1, None)].into_iter().chain(later);
            Safehouse::new(messages.collect()).map(|it| it.count())
        };
        let closes_none = |number| {
            let message = message(number, None).id;
            Err(SafehouseError::ClosesNoQuestion { message })
        };

        assert_eq!(of(vec![question(2, Some(1)), settled(3, 2)]), Ok(3));
        assert_eq!(of(vec![settled(2, 1), answer(3, 1, Comes::Later)]), Ok(3));
        assert_eq!(of(vec![settled(2, 1), settled(3, 1)]), closes_none(3));
        let answered = answer(2, 1, Comes::First);
        assert_eq!(of(vec![answered, question(3, Some(1))]), closes_none(3));
        let of_another = Message {
            by: agent.clone(),
            ..settled(2, 1)
        };
        assert_eq!(of(vec![of_another]), closes_none(2));
        let with_subject = Message {
            subject: message(1, None).subject,
            ..settled(2, 1)
        };
        let message = with_subject.id.clone();
        assert_eq!(
            of(vec![with_subject]),
            Err(SafehouseError::SettledWithSubject { message })
        );
    }

    #[test]
    fn nothing_that_was_kept_passes_over_what_is_final() {
        let question = |number, instead_of: Option<u64>, undoing| Message {
            kind: Kind::Question {
                asks: Box::new(Asks::new(None, None, undoing, None, None).unwrap()),
                instead_of: instead_of.map(|it| message(it, None).id),
            },
            ..message(number, instead_of)
        };
        let settled = |how| Message {
            kind: Kind::Settled { how },
            subject: None,
            ..message(2, Some(1))
        };
        let of = |second: Message| {
            let messages = vec![question(1, None, Some(Undoing::Final)), second];
            Safehouse::new(messages).map(|it| it.count())
        };
        let refused = Err(SafehouseError::PassesFinal {
            message: message(2, None).id,
        });

        assert_eq!(of(settled(Settled::TakenBack)), Ok(2));
        assert_eq!(of(settled(Settled::WentOn { took: None })), refused);
        assert_eq!(of(question(2, Some(1), Some(Undoing::Final))), Ok(2));
        assert_eq!(of(question(2, Some(1), None)), refused);
        let can_be_undone = Some(Undoing::CanBeUndone);
        assert_eq!(of(question(2, Some(1), can_be_undone)), refused);
    }

    #[test]
    fn a_message_of_another_safehouse_is_not_in_it() {
        let mut other = message(2, Some(1));
        other.safehouse = "sh-7f3a9c-2".parse().unwrap();

        assert_eq!(
            Safehouse::new(vec![message(1, None), other.clone()]),
            Err(SafehouseError::InAnother {
                message: other.id,
                safehouse: other.safehouse,
            })
        );
    }
}
