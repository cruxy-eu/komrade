//! My answer as a message, for an agent whose command is gone that waited for it.

use std::fmt;

use komrade_kernel::{QuestionId, SessionId};

use crate::asked::{Asked, Part};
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

/// What came of a letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mailed {
    Sent,
    /// The session has no address, or takes no mail.
    NoMailbox,
    /// The session is no more, so nobody is left to have it.
    SessionEnded,
    /// It was not sent, or that is not known. The same letter may be sent later.
    NotNow,
}

/// Who brings a letter to a session. Whoever hosts the questions fills it from the mail.
pub trait Couriers: Send + Sync + 'static {
    /// Brings `letter` to `session`, from me. The one to the question `id` arrives once, however often it is sent.
    fn mail(
        &self,
        session: &SessionId,
        id: &QuestionId,
        letter: &Letter,
    ) -> impl Future<Output = Mailed> + Send;
}
