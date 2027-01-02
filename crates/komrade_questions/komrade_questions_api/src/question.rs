use std::collections::BTreeSet;
use std::fmt;

use komrade_kernel::{ItemNumber, QuestionId, Repository, SessionAddress, SessionId, TicketKey};
use serde::{Deserialize, Serialize};

use crate::{CodePiece, Timestamp};

/// What somebody asked or answered, or a line of the code that it is about. With `serde` it is that text.
///
/// Its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QuestionText(String);

impl QuestionText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for QuestionText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "QuestionText({} bytes)", self.0.len())
    }
}

/// Something that an agent wants of me.
///
/// `{ "id": "q-4k2m9x7a…", "asker": { "session": "a1b2c3d4", "address": "claude@kp/api" },
/// "standing": "works-on", "asked": { … }, "asked_at": "2026-12-29T13:58:02Z" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub id: QuestionId,
    pub asker: Asker,
    /// What it is about, as that was when it was asked. Missing when nothing is known of that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<QuestionRef>,
    pub standing: Standing,
    pub asked: Asked,
    #[serde(default, skip_serializing_if = "Facts::is_empty")]
    pub facts: Facts,
    /// The code that it is about. An open question has the lines, and one that ended only when it is
    /// [read](crate::ReadQuestion) by itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<CodePiece>,
    pub asked_at: Timestamp,
}

/// Something that a question refers to:
/// `{ "kind": "pull-request", "repository": "github.com/acme/widgets", "number": 13 }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum QuestionRef {
    PullRequest {
        repository: Repository,
        number: ItemNumber,
    },
    /// `{ "kind": "ticket", "key": "SHOP-41" }`, as its asker names it.
    Ticket { key: TicketKey },
    /// A kind that this client does not know. It shows nothing for it.
    #[serde(other)]
    Unknown,
}

/// What an agent does while its question is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Standing {
    /// It asked in a dialog, and does nothing until that ends.
    StandsStill,
    /// It asked and works on, or ended its turn.
    WorksOn,
    #[serde(other)]
    Unknown,
}

/// What its agent says around a question, as far as it does. A dialog has none of it.
///
/// `{ "holds_up": "the release of 0.19", "without_an_answer": "I take `main`.", "undoing": "final" }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// What else waits for the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds_up: Option<QuestionText>,
    /// What happens when I say nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub without_an_answer: Option<QuestionText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoing: Option<Undoing>,
}

impl Facts {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Whether what I decide can be turned round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Undoing {
    CanBeUndone,
    Final,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asker {
    pub session: SessionId,
    /// What the session was called when it asked. Missing for a free one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<SessionAddress>,
    /// The helper of its agent that asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper: Option<String>,
}

/// `{ "kind": "choice", "parts": [ … ] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Asked {
    Choice {
        parts: Vec<Part>,
    },
    #[serde(other)]
    Unknown,
}

/// `{ "text": "Which colour?", "title": "Colour", "choices": [{ "answer": "Red", "leads_to": "It stands out." }],
/// "advice": { "is": "recommends", "answer": 1 }, "pick": "one" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub text: QuestionText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<QuestionText>,
    /// What is good to know for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<QuestionText>,
    /// The answers to choose from. Without any, only own words answer it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// What the agent would do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advice: Option<Advice>,
    pub pick: Pick,
    /// Whether its dialog shows more than there is here: something was too long, or cannot be said here.
    #[serde(default, skip_serializing_if = "is_not")]
    pub is_cut: bool,
}

/// `{ "is": "recommends", "answer": 1, "why": "Nothing needs a port." }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Advice {
    Recommends {
        /// The number of the answer, from 1.
        answer: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<QuestionText>,
    },
    /// It recommends none.
    Nothing { why: QuestionText },
    #[serde(other)]
    Unknown,
}

fn is_not(it: &bool) -> bool {
    !it
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub answer: QuestionText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leads_to: Option<QuestionText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pick {
    One,
    Several,
}

/// The answer to one part: `{ "answers": [2], "words": "…" }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartGiven {
    /// The numbers of the answers that were chosen, from 1.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub answers: BTreeSet<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<QuestionText>,
}

/// A question that is not over, with these two next to what the question says:
/// `{ …, "sent": { "given": [{ "answers": [2] }], "at": "2026-12-29T14:02:11Z" }, "answered": "here" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenQuestion {
    #[serde(flatten)]
    pub question: Question,
    /// What I answered from here. Its agent does not have it yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<Sent>,
    /// Where an answer would reach its agent now.
    pub answered: AnsweredWhere,
}

/// Where a question can be answered now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnsweredWhere {
    Here,
    /// In its terminal alone.
    InItsTerminal,
}

/// An answer from here: `{ "given": [{ "answers": [2] }], "at": "2026-12-29T14:02:11Z" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    pub given: Vec<PartGiven>,
    pub at: Timestamp,
}

/// A question that ended. How stands next to what the question says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Over {
    #[serde(flatten)]
    pub question: Question,
    /// What I answered from here, whatever its agent went on with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<Sent>,
    pub how: How,
    pub at: Timestamp,
    /// What I answered after its agent was told `sent`, each in the place of the one before. The last one counts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<Change>,
}

/// An answer that takes the place of the one before it, with whether its agent has it:
/// `{ "given": [{ "answers": [1] }], "at": "2026-12-29T14:07:40Z", "reached": "its-session" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    #[serde(flatten)]
    pub sent: Sent,
    pub reached: Reached,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reached {
    /// It is sent as soon as it can be.
    NotYet,
    /// The session has it as mail.
    ItsSession,
    /// The session has it as mail, and no agent ran there then that would read it.
    ItsMailbox,
    /// The session ended before it had the mail, or takes none.
    Nobody,
    #[serde(other)]
    Unknown,
}

impl Over {
    /// What I answered from here last, which counts. `None` when I did not, or when it was answered in its terminal: nothing
    /// from here takes the place of that.
    pub fn last_answer(&self) -> Option<&Sent> {
        if let Some(change) = self.changes.last() {
            return Some(&change.sent);
        }
        match self.how {
            How::InItsTerminal { .. } => None,
            How::Answered
            | How::InItsMailbox
            | How::WentOn
            | How::NotKnown
            | How::AskerGone
            | How::Unknown => self.sent.as_ref(),
        }
    }

    /// Whether my last answer went to a session in which no agent ran then that would read it.
    pub fn nobody_reads(&self) -> bool {
        match self.changes.last() {
            Some(change) => change.reached == Reached::ItsMailbox,
            None => self.how == How::InItsMailbox,
        }
    }

    /// The answer that its agent goes by, as far as anybody knows. `None` also when it went on without the one that I gave.
    pub fn counts(&self) -> Option<&[PartGiven]> {
        match &self.how {
            How::InItsTerminal { given } if self.changes.is_empty() => given.as_deref(),
            How::WentOn if self.changes.is_empty() => None,
            How::InItsTerminal { .. }
            | How::WentOn
            | How::Answered
            | How::InItsMailbox
            | How::NotKnown
            | How::AskerGone
            | How::Unknown => self.last_answer().map(|it| it.given.as_slice()),
        }
    }
}

/// `{ "is": "in-its-terminal", "given": [{ "answers": [1] }] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum How {
    /// Its agent has the answer from here.
    Answered,
    /// Its session has the answer from here as mail, and no agent ran there then that would read it.
    InItsMailbox,
    /// Its agent says that its dialog ended with this. Without `given` it was answered, and with what is not known.
    InItsTerminal {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        given: Option<Vec<PartGiven>>,
    },
    /// Its agent went on without an answer: its dialog ended with none, as when the time for it was over, or I interrupted
    /// the agent while it stood.
    WentOn,
    /// Its agent went on, and nobody said what its dialog ended with, so I may have answered in its terminal.
    NotKnown,
    /// Its agent runs no more.
    AskerGone,
    #[serde(other)]
    Unknown,
}
