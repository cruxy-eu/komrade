//! My answer as a message, for an agent whose command is gone that waited for it.

use std::fmt;

use chrono::{DateTime, Utc};
use komrade_kernel::{QuestionId, SessionId};

use crate::asked::{Asked, Part};
use crate::changing::Reaches;
use crate::given::{Given, PartGiven};
use crate::questions::Question;

/// What an agent is told of my answer, in words that say by themselves which question it is to.
#[derive(Clone, PartialEq, Eq)]
pub struct Letter {
    subject: String,
    body: String,
}

impl Letter {
    /// How much of the question is repeated. Its agent asked it, and only has to know it again.
    const ASKED_LONGEST: usize = 300;

    pub(crate) fn of(question: &Question, given: &Given) -> Self {
        let Asked::Choice(parts) = &question.asked;
        let answered = parts.iter().zip(given.iter()).map(|(part, given)| {
            format!(
                "You asked:\n{}\n\nThe answer:\n{}",
                beginning(part.text().as_str()),
                in_words(part, given)
            )
        });
        Self {
            subject: format!("Your question {} was answered", question.id.short()),
            body: answered.collect::<Vec<_>>().join("\n\n"),
        }
    }

    /// That `given` counts now, and takes the place of what its agent was told before and may have acted on.
    pub(crate) fn instead(question: &Question, before: Before<'_>, given: &Given) -> Self {
        let Asked::Choice(parts) = &question.asked;
        let (before, says) = match before {
            Before::Told(before) => (before, "that you were told before"),
            Before::MayBeTold(before) if before != given => {
                (before, "before, which you may have been told")
            }
            // Its agent knows of nothing that this takes the place of.
            Before::MayBeTold(_) | Before::NotTold => return Self::of(question, given),
        };
        let both = before.iter().zip(given.iter());
        let answered = parts.iter().zip(both).map(|(part, (before, given))| {
            format!(
                "You asked:\n{}\n\nThe answer before, which does not count any more:\n{}\n\nThe answer now:\n{}",
                beginning(part.text().as_str()),
                beginning(&in_words(part, before)),
                in_words(part, given)
            )
        });
        let answered: Vec<_> = answered.collect();
        Self {
            subject: format!(
                "Your question {} has another answer now",
                question.id.short()
            ),
            body: format!(
                "I changed my answer. This one takes the place of the one {says}.\n\n{}",
                answered.join("\n\n")
            ),
        }
    }

    pub fn subject(&self) -> &str {
        &self.subject
    }

    pub fn body(&self) -> &str {
        &self.body
    }
}

impl fmt::Debug for Letter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Letter({} bytes)", self.body.len())
    }
}

fn beginning(text: &str) -> String {
    match text.char_indices().nth(Letter::ASKED_LONGEST) {
        None => text.to_owned(),
        Some((end, _)) => format!("{}…", &text[..end]),
    }
}

/// The answers that I chose with their numbers, and then my own words.
fn in_words(part: &Part, given: &PartGiven) -> String {
    let chosen = given.answers.iter().filter_map(|number| {
        let choice = part.choices().get(number.checked_sub(1)?)?;
        Some(format!("{number}. {}", choice.answer().as_str()))
    });
    let words = given.words.iter().map(|it| it.as_str().to_owned());
    chosen.chain(words).collect::<Vec<_>>().join("\n")
}

/// What an agent has of my answers when it is told another one.
#[derive(Clone, Copy)]
pub(crate) enum Before<'a> {
    Told(&'a Given),
    /// Nobody knows whether it was.
    MayBeTold(&'a Given),
    NotTold,
}

/// What tells a letter from every other one: the question, and which answer to it the letter has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LetterId {
    pub question: QuestionId,
    pub answer: WhichAnswer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhichAnswer {
    First,
    /// The [`Change`](crate::Change) that I made at this moment. Its place would not tell it: after a restart without one that
    /// was not kept, another one has the same.
    Change(DateTime<Utc>),
}

impl fmt::Display for LetterId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.answer {
            WhichAnswer::First => write!(f, "{}", self.question),
            WhichAnswer::Change(at) => {
                let (seconds, rest) = (at.timestamp(), at.timestamp_subsec_nanos());
                write!(f, "{}-{seconds}{rest:09}", self.question)
            }
        }
    }
}

/// What came of a letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mailed {
    Sent,
    /// Its session has it, and no agent runs there that would read it.
    NobodyReads,
    /// The session has no address, or takes no mail.
    NoMailbox,
    /// The session is no more, so nobody is left to have it.
    SessionEnded,
    /// It was not sent, so nobody has it. The same letter may be sent later.
    NotSent,
    /// Nobody knows whether it was sent. The same letter finds out.
    NotKnown,
}

/// Who brings a letter to a session. Whoever hosts the questions fills it from the mail.
pub trait Couriers: Send + Sync + 'static {
    /// Brings `letter` to `session`, from me. The one with this `id` arrives once, however often it is sent.
    fn mail(
        &self,
        session: &SessionId,
        id: &LetterId,
        letter: &Letter,
    ) -> impl Future<Output = Mailed> + Send;

    /// Whether a letter would reach `session` now.
    fn reaches(&self, session: &SessionId) -> impl Future<Output = Reaches> + Send;
}
