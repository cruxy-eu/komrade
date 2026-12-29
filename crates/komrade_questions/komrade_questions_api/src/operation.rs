use komrade_control_api::{AnyOperation, Operation};
use komrade_kernel::QuestionId;
use serde::{Deserialize, Serialize};

use crate::{AnsweredWhere, Asked, How, OpenQuestion, Part, PartGiven, Questions, Timestamp};

/// Any operation of the questions, as one value: what a server reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum QuestionsOperation {
    Ask(Ask),
    WaitForAnswer(WaitForAnswer),
    DialogBegan(DialogBegan),
    DialogEnded(DialogEnded),
    Answer(Answer),
}

impl AnyOperation for QuestionsOperation {
    const NAMES: &'static [&'static str] = &[
        Ask::NAME,
        WaitForAnswer::NAME,
        DialogBegan::NAME,
        DialogEnded::NAME,
        Answer::NAME,
    ];
}

/// Who of a session says it, and when. Which session it is, its token says.
///
/// `{ "run": "0c7e55aa", "process": 4711, "helper": "a7", "prompt": "7c41e0b2", "order": 814 }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speaker {
    /// Which start of an agent it is. No other start has this ID.
    pub run: String,
    /// The process of that agent, which tells it from one that it runs itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<u32>,
    /// The helper of the agent that says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper: Option<String>,
    /// The prompt that its turn began with, by the ID that the agent CLI gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// When it happened, by the clock of the machine that the reports of an agent go by.
    pub order: u64,
}

/// `ask`: puts a question on the list. The same one again, with the same ID, asks nothing new.
///
/// `{ "operation": "ask", "id": "q-4k2m9x7a", "speaker": { … }, "asked": { "kind": "choice", "parts": [ … ] },
/// "answered": "here" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    /// Made by whoever asks, at random.
    pub id: QuestionId,
    /// With the moment at which it asked, which is the same each time that it asks again.
    pub speaker: Speaker,
    pub asked: Asked,
    /// The dialog that asks it, as [`AskTaken`] said the first time. It is for a daemon that started since then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialog: Option<String>,
    /// When it asked first, which is the same each time that it asks again.
    pub asked_at: Timestamp,
    pub answered: AnsweredWhere,
}

impl Operation for Ask {
    type Feature = Questions;
    const NAME: &'static str = "ask";
    type Answer = AskTaken;
    type Error = AskError;
}

/// `{ "dialog": "toolu_01TYB6hJ" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskTaken {
    /// The dialog that asks it, by [`DialogBegan`]. Missing when that is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialog: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum AskError {
    #[error("only a session asks")]
    NoSession,
    #[error("that is no question: {reason}")]
    NotValid { reason: String },
    /// Whose it is and what it says is not told.
    #[error("`{id}` is another question")]
    Another { id: QuestionId },
    #[error("a session has at most {most} open questions")]
    TooMany { most: usize },
    #[error("the daemon refused the question, for a reason that this komrade does not know")]
    #[serde(other)]
    Unknown,
}

/// `wait-for-answer`: waits for the answer to a question of its own, and changes nothing.
///
/// `{ "operation": "wait-for-answer", "id": "q-4k2m9x7a" }`
///
/// It says that the question is open after 20 seconds, which is sooner than a client gives up. Whoever waits longer asks
/// again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitForAnswer {
    pub id: QuestionId,
}

impl Operation for WaitForAnswer {
    type Feature = Questions;
    const NAME: &'static str = "wait-for-answer";
    type Answer = Waited;
    type Error = WaitForAnswerError;
}

/// `{ "is": "answered", "given": [{ "answers": [2] }] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Waited {
    Answered {
        given: Vec<PartGiven>,
    },
    /// It ended without an answer from here.
    Over,
    Open,
    /// There is no such question of this session, as after a restart of the daemon: ask it again, with the same ID.
    NotKnown,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum WaitForAnswerError {
    #[error("only the session that asked waits for an answer")]
    NoSession,
    #[error("the daemon refused to wait, for a reason that this komrade does not know")]
    #[serde(other)]
    Unknown,
}

/// `dialog-began`: says that an agent is about to ask me something in a dialog, with the ID that its agent CLI gives that.
///
/// `{ "operation": "dialog-began", "speaker": { … }, "dialog": "toolu_01TYB6hJ", "parts": [ … ] }`
///
/// It is said before the [question](Ask) of it is asked, which comes from where an agent CLI does not name the ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogBegan {
    /// With the moment at which it began.
    pub speaker: Speaker,
    pub dialog: String,
    /// What it asks, as [`Ask`] has it.
    pub parts: Vec<Part>,
}

impl Operation for DialogBegan {
    type Feature = Questions;
    const NAME: &'static str = "dialog-began";
    type Answer = ();
    type Error = DialogError;
}

/// `dialog-ended`: says what a dialog of an agent ended with. It ends the question of that dialog and no other.
///
/// `{ "operation": "dialog-ended", "speaker": { … }, "dialog": "toolu_01TYB6hJ",
/// "ended": { "with": "answer", "given": [{ "answers": [1] }] } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogEnded {
    pub speaker: Speaker,
    pub dialog: String,
    pub ended: EndedWith,
}

/// `{ "with": "answer", "given": [{ "answers": [1] }] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "with", rename_all = "kebab-case")]
pub enum EndedWith {
    Answer {
        given: Vec<PartGiven>,
    },
    /// Nothing was answered, as when the time for it was over.
    Nothing,
    /// It was answered, and whoever says it cannot read what with.
    #[serde(other)]
    NotKnown,
}

impl Operation for DialogEnded {
    type Feature = Questions;
    const NAME: &'static str = "dialog-ended";
    type Answer = ();
    type Error = DialogError;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum DialogError {
    #[error("only a session says what its dialog does")]
    NoSession,
    #[error("that is no question: {reason}")]
    NotValid { reason: String },
    #[error("the daemon did not take it, for a reason that this komrade does not know")]
    #[serde(other)]
    Unknown,
}

/// `answer`: answers a question. It is refused to a session. It takes the place of an earlier one that the agent
/// was not given yet, and is refused after that.
///
/// `{ "operation": "answer", "id": "q-4k2m9x7a", "given": [{ "answers": [2] }] }`
///
/// Its answer is the question as it is then: its agent does not have the answer yet. That it does,
/// [`QuestionsChange::QuestionLeft`](crate::QuestionsChange::QuestionLeft) says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub id: QuestionId,
    /// For each part, in their order.
    pub given: Vec<PartGiven>,
}

impl Operation for Answer {
    type Feature = Questions;
    const NAME: &'static str = "answer";
    type Answer = OpenQuestion;
    type Error = AnswerError;
}

/// Why an answer was not taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum AnswerError {
    #[error("the user alone answers what agents ask")]
    NotYours,
    #[error("there is no question `{id}`")]
    NoSuchQuestion { id: QuestionId },
    #[error("`{id}` can only be answered in its terminal")]
    InItsTerminal { id: QuestionId },
    #[error("`{id}` was answered already")]
    Answered {
        id: QuestionId,
        given: Vec<PartGiven>,
    },
    #[error("`{id}` is over")]
    Over { id: QuestionId, how: How },
    #[error("that does not answer `{id}`: {reason}")]
    NotGiven { id: QuestionId, reason: String },
    #[error("the daemon refused the answer, for a reason that this komrade does not know")]
    #[serde(other)]
    Unknown,
}
