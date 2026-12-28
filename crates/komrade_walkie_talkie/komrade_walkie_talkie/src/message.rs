//! A message, and the safehouse of those that answer one another.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MessageId, SafehouseId, SessionId};

use crate::text::{Body, Options, RequestId, Subject};

/// What kind of message it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// Something the recipient should know.
    Note,
    /// Something the sender needs answered, with the answers to choose from when it gives any.
    Question { options: Option<Options> },
    /// The answer to a question.
    Answer,
    /// Something is wrong, and the recipient must act.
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

/// One thing that one address says to another. It never changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: MessageId,
    pub safehouse: SafehouseId,
    pub from: Address,
    pub by: Writer,
    pub to: Address,
    /// Whom its sender wrote it to, as they typed it. A short form can mean somebody else later.
    pub typed_to: String,
    pub kind: Kind,
    pub subject: Subject,
    pub body: Body,
    pub in_reply_to: Option<MessageId>,
    /// What its sender calls the request that sent it.
    pub request: RequestId,
    pub sent_at: DateTime<Utc>,
}

/// What a list or a window says of a message: all but what it says at length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageSummary {
    pub id: MessageId,
    pub safehouse: SafehouseId,
    pub from: Address,
    pub kind: Kind,
    pub subject: Subject,
    pub sent_at: DateTime<Utc>,
}

impl From<&Message> for MessageSummary {
    fn from(message: &Message) -> Self {
        Self {
            id: message.id.clone(),
            safehouse: message.safehouse.clone(),
            from: message.from.clone(),
            kind: message.kind.clone(),
            subject: message.subject.clone(),
            sent_at: message.sent_at,
        }
    }
}

impl Message {
    /// Whether `address` sent or received it.
    pub fn concerns(&self, address: &Address) -> bool {
        self.from == *address || self.to == *address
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
    #[error("the first message of a safehouse opens it and answers none, and `{message}` does not")]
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
}

impl Safehouse {
    pub fn new(messages: Vec<Message>) -> Result<Self, SafehouseError> {
        let mut messages = messages.into_iter();
        let first = messages.next().ok_or(SafehouseError::Empty)?;
        if first.in_reply_to.is_some()
            || first.kind == Kind::Answer
            || first.safehouse != SafehouseId::opened_by(&first.id)
        {
            return Err(SafehouseError::NotOpened { message: first.id });
        }
        let mut before = BTreeSet::from([first.id.clone()]);
        let later: Vec<_> = messages.collect();
        for message in &later {
            let id = message.id.clone();
            if message.safehouse != first.safehouse {
                return Err(SafehouseError::InAnother {
                    message: id,
                    safehouse: message.safehouse.clone(),
                });
            }
            if !(message.in_reply_to.as_ref()).is_some_and(|answered| before.contains(answered)) {
                return Err(SafehouseError::AnswersNone { message: id });
            }
            if !before.insert(id.clone()) {
                return Err(SafehouseError::Twice { message: id });
            }
        }
        Ok(Self { first, later })
    }

    pub fn id(&self) -> &SafehouseId {
        &self.first.safehouse
    }

    /// The subject of its first message.
    pub fn subject(&self) -> &Subject {
        &self.first.subject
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

    fn message(number: u64, answers: Option<u64>) -> Message {
        let id = |number: u64| -> MessageId { format!("msg-7f3a9c-{number}").parse().unwrap() };
        Message {
            id: id(number),
            safehouse: "sh-7f3a9c-1".parse().unwrap(),
            from: "tom".parse().unwrap(),
            by: Writer::Me,
            to: "claude@kp/main".parse().unwrap(),
            typed_to: "claude@main".to_owned(),
            kind: Kind::Note,
            subject: Subject::new("The port").unwrap(),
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
