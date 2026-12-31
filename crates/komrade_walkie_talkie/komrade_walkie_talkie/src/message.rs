//! A message, and the safehouse of those that answer one another.

use std::collections::BTreeSet;
use std::fmt;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MessageId, RequestId, SafehouseId, SessionId, WorkspaceAddress};

use crate::text::{Body, Subject};

/// What kind of message it is. What asks something and what answers are notes like any other: the words say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Something the recipient should know, or is asked.
    Note,
    /// The work of its sender stands still until its recipient, another agent, acts.
    Escalation,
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

/// What a message comes after in its safehouse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Follows {
    /// The last one that its sender could see. The message is one of its own, and no reply.
    Last(MessageId),
    Reply(RepliedTo),
}

impl Follows {
    pub fn message(&self) -> &MessageId {
        match self {
            Self::Last(message) => message,
            Self::Reply(replied_to) => &replied_to.message,
        }
    }
}

/// The message that a reply is to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepliedTo {
    pub message: MessageId,
    /// Who wrote that one, as they were called then: a yes counts for whoever asked alone.
    pub from: Address,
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
    /// None in the one that opened its safehouse.
    pub follows: Option<Follows>,
    /// What its sender calls the request that sent it.
    pub request: RequestId,
    pub sent_at: DateTime<Utc>,
}

impl Message {
    /// The message that this one replies to. One that is only sent into the same safehouse replies to none.
    pub fn replied_to(&self) -> Option<&RepliedTo> {
        match &self.follows {
            Some(Follows::Reply(replied_to)) => Some(replied_to),
            Some(Follows::Last(_)) | None => None,
        }
    }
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
        follows: Option<Follows>,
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
            follows,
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
    pub kind: Kind,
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
            kind: message.kind,
            subject: message.subject.clone(),
            sent_at: message.sent_at,
        }
    }
}

impl Message {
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
#[ddd::aggregate]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Safehouse {
    first: Message,
    later: Vec<Message>,
}

/// What is known of a message without its text: where it is, and who sent and received it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    pub id: MessageId,
    pub safehouse: SafehouseId,
    pub from: Address,
    pub by: Writer,
    pub to: Address,
    pub holder: Holder,
}

impl From<&Message> for Envelope {
    fn from(message: &Message) -> Self {
        Self {
            id: message.id.clone(),
            safehouse: message.safehouse.clone(),
            from: message.from.clone(),
            by: message.by.clone(),
            to: message.to.clone(),
            holder: message.holder.clone(),
        }
    }
}

/// A message as whoever replies to it needs it, and who is in its safehouse. No text is in it, and nothing that a damaged
/// text keeps from being known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenToReply {
    message: Envelope,
    /// How many messages the safehouse has.
    count: usize,
    /// Everybody who sent or received one of them, but for whoever cannot be read.
    holders: BTreeSet<Holder>,
}

/// To whom a reply goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OtherEnd<'a> {
    /// Whoever wrote the message, and may wait for a reply.
    Writer {
        holder: Holder,
        address: &'a Address,
    },
    /// Whoever got it, because its writer adds something to it.
    Recipient {
        holder: Holder,
        address: &'a Address,
    },
}

impl OpenToReply {
    /// `message`, in a safehouse with `others`: of each other message there, who sent and received it, as far as that can be
    /// read.
    pub fn new(message: Envelope, others: impl IntoIterator<Item = Vec<Holder>>) -> Self {
        let mut count = 1;
        let mut holders = BTreeSet::from([Holder::from(&message.by), message.holder.clone()]);
        for ends in others {
            count += 1;
            holders.extend(ends);
        }
        Self {
            message,
            count,
            holders,
        }
    }

    pub(crate) fn count(&self) -> usize {
        self.count
    }

    /// Whether `holder` sent or received a message of its safehouse.
    pub(crate) fn is_with(&self, holder: &Holder) -> bool {
        self.holders.contains(holder)
    }

    /// To whom a reply of `by` goes.
    pub(crate) fn other_end(&self, by: &Writer) -> OtherEnd<'_> {
        let message = &self.message;
        match message.by == *by {
            true => OtherEnd::Recipient {
                holder: message.holder.clone(),
                address: &message.to,
            },
            false => OtherEnd::Writer {
                holder: Holder::from(&message.by),
                address: &message.from,
            },
        }
    }

    /// The reply to it. It has no subject, so nothing that somebody else wrote is said by whoever replies.
    pub fn reply(&self, draft: Draft) -> Message {
        let Envelope {
            id,
            safehouse,
            from,
            ..
        } = &self.message;
        let replied_to = RepliedTo {
            message: id.clone(),
            from: from.clone(),
        };
        let replies = Some(Follows::Reply(replied_to));
        draft.into_message(safehouse.clone(), replies, Kind::Note, None)
    }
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
    #[error("`{message}` goes on from no message before it")]
    GoesOnFromNone { message: MessageId },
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
    pub fn open(draft: Draft, kind: Kind, subject: Subject) -> Message {
        let safehouse = SafehouseId::opened_by(&draft.id);
        draft.into_message(safehouse, None, kind, Some(subject))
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
        kind: Kind,
        subject: Subject,
    ) -> Result<Message, NotInSafehouse> {
        self.holds(last)?;
        let after = Some(Follows::Last(last.clone()));
        Ok(draft.into_message(self.id().clone(), after, kind, Some(subject)))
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
        if first.follows.is_some()
            || first.subject.is_none()
            || first.safehouse != SafehouseId::opened_by(&first.id)
        {
            return Err(SafehouseError::NotOpened { message: first.id });
        }
        let mut before = BTreeSet::from([&first.id]);
        let later: Vec<_> = messages.collect();
        for message in &later {
            let id = message.id.clone();
            if message.safehouse != first.safehouse {
                return Err(SafehouseError::InAnother {
                    message: id,
                    safehouse: message.safehouse.clone(),
                });
            }
            if !(message.follows.as_ref()).is_some_and(|it| before.contains(it.message())) {
                return Err(SafehouseError::GoesOnFromNone { message: id });
            }
            if !before.insert(&message.id) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn message(number: u64, goes_on_from: Option<u64>) -> Message {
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
            follows: goes_on_from.map(|it| Follows::Last(id(it))),
            request: RequestId::new("r-00000001").unwrap(),
            sent_at: DateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn each_later_message_goes_on_from_one_before_it() {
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
                SafehouseError::GoesOnFromNone { message: id(2) },
            ),
            (
                vec![message(1, None), message(2, Some(3)), message(3, Some(1))],
                SafehouseError::GoesOnFromNone { message: id(2) },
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
        let id = |number: u64| message(number, None).id;
        let escalation = Kind::Escalation;

        let first = Safehouse::open(
            draft(1, Writer::Me),
            escalation,
            subject("The disk is full"),
        );
        assert_eq!(first.kind, Kind::Escalation);
        let safehouse = Safehouse::new(vec![first.clone()]).unwrap();
        let more = safehouse.go_on(&id(1), draft(2, agent()), Kind::Note, subject("The port"));
        let more = more.unwrap();
        assert_eq!(
            (more.kind, &more.subject),
            (Kind::Note, &Some(subject("The port")))
        );
        let asked = OpenToReply::new(Envelope::from(&first), []);
        let reply = asked.reply(draft(3, agent()));
        assert_eq!((reply.kind, &reply.subject), (Kind::Note, &None));
        let replied_to = RepliedTo {
            message: id(1),
            from: first.from.clone(),
        };
        assert_eq!(reply.replied_to(), Some(&replied_to));
        assert_eq!(more.replied_to(), None, "it is about something else");

        let safehouse = Safehouse::new(vec![first, more, reply]).unwrap();
        assert_eq!(
            safehouse.go_on(&id(9), draft(7, agent()), Kind::Note, subject("The port")),
            Err(NotInSafehouse {
                message: id(9),
                safehouse: "sh-7f3a9c-1".parse().unwrap(),
            })
        );
    }

    #[test]
    fn a_message_that_is_open_to_a_reply_counts_itself_and_whoever_is_known_of_the_others() {
        let agent = |id: &str| Holder::Session { id: id.into() };
        let asked = message(1, None);
        let ends = [Holder::from(&asked.by), asked.holder.clone()];

        let alone = OpenToReply::new(Envelope::from(&asked), []);
        let nobody_known = Vec::new();
        let others = [vec![agent("a"), agent("b")], nobody_known, vec![agent("b")]];
        let open = OpenToReply::new(Envelope::from(&asked), others);

        assert_eq!((alone.count(), open.count()), (1, 4));
        for holder in &ends {
            assert!(alone.is_with(holder) && open.is_with(holder));
        }
        for other in [agent("a"), agent("b")] {
            assert!(open.is_with(&other) && !alone.is_with(&other));
        }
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
