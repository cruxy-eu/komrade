use komrade_control_api::{AnyOperation, Operation};
use komrade_kernel::{QuestionId, TicketKey};
use serde::{Deserialize, Serialize};

use crate::{
    AnsweredWhere, Asked, AskedCode, DeleteQuestion, Facts, How, OpenQuestion, Over, Part,
    PartGiven, Question, Questions, ReadLog, ReadQuestion, Sent, Standing, Timestamp,
};

/// Any operation of the questions, as one value: what a server reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum QuestionsOperation {
    Ask(Ask),
    WaitForAnswer(WaitForAnswer),
    TookAnswer(TookAnswer),
    FindQuestion(FindQuestion),
    DialogOpened(DialogOpened),
    DialogEnded(DialogEnded),
    Answer(Answer),
    ReadLog(ReadLog),
    ReadQuestion(ReadQuestion),
    DeleteQuestion(DeleteQuestion),
}

impl AnyOperation for QuestionsOperation {
    const NAMES: &'static [&'static str] = &[
        Ask::NAME,
        WaitForAnswer::NAME,
        TookAnswer::NAME,
        FindQuestion::NAME,
        DialogOpened::NAME,
        DialogEnded::NAME,
        Answer::NAME,
        ReadLog::NAME,
        ReadQuestion::NAME,
        DeleteQuestion::NAME,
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
/// `{ "operation": "ask", "id": "q-4k2m9x7a…", "speaker": { … }, "standing": "stands-still",
/// "asked": { "kind": "choice", "parts": [ … ] },
/// "answered": "here" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    /// Made by whoever asks, [of the dialog](crate::question_of_dialog) that asks it.
    pub id: QuestionId,
    /// With the moment at which it asked, which is the same each time that it asks again.
    pub speaker: Speaker,
    pub standing: Standing,
    pub asked: Asked,
    #[serde(default, skip_serializing_if = "Facts::is_empty")]
    pub facts: Facts,
    /// The code that it is about.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<AskedCode>,
    /// When it asked first, which is the same each time that it asks again.
    pub asked_at: Timestamp,
    pub answered: AnsweredWhere,
    /// The ticket that it is about, by the key that its tracker uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<TicketKey>,
}

impl Operation for Ask {
    type Feature = Questions;
    const NAME: &'static str = "ask";
    type Answer = ();
    type Error = AskError;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum AskError {
    #[error("only a session asks")]
    NoSession,
    #[error("that is no question: {reason}")]
    NotValid { reason: String },
    /// It has the ID of another one. Whose that is and what it says is not told.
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
/// `{ "operation": "wait-for-answer", "id": "q-4k2m9x7a…" }`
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
    UnknownQuestion,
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

/// `took-answer`: says that the answer to a question of its own arrived, as once a command printed it. That ends the
/// question. Said twice, or of one that has no answer, it does nothing.
///
/// `{ "operation": "took-answer", "id": "q-4k2m9x7a…" }`
///
/// It is for an agent that [works on](Standing::WorksOn). Of a dialog, [`DialogEnded`] says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TookAnswer {
    pub id: QuestionId,
}

impl Operation for TookAnswer {
    type Feature = Questions;
    const NAME: &'static str = "took-answer";
    type Answer = ();
    type Error = TookAnswerError;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum TookAnswerError {
    #[error("only the session that asked takes an answer")]
    NoSession,
    #[error("the daemon did not take it, for a reason that this komrade does not know")]
    #[serde(other)]
    Unknown,
}

/// `find-question`: which questions of its own a session means by the beginning of an ID. An ID is long, and what komrade
/// prints of one is its beginning.
///
/// `{ "operation": "find-question", "typed": "q-4k2m9x7a" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindQuestion {
    pub typed: String,
}

impl Operation for FindQuestion {
    type Feature = Questions;
    const NAME: &'static str = "find-question";
    type Answer = Found;
    type Error = FindQuestionError;
}

/// `{ "questions": [{ "id": "q-4k2m9x7a…", … }] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    /// Also those that are over, for as long as the daemon knows them.
    pub questions: Vec<Question>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum FindQuestionError {
    #[error("only a session has questions of its own")]
    NoSession,
    #[error("the daemon did not look for it, for a reason that this komrade does not know")]
    #[serde(other)]
    Unknown,
}

/// `dialog-opened`: says that a dialog opened and waits for me, and asks which question is its own.
///
/// `{ "operation": "dialog-opened", "speaker": { … }, "parts": [ … ] }`
///
/// It comes from where an agent CLI does not say which dialog it is. The question was [asked](Ask) right before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogOpened {
    /// With the moment at which it opened.
    pub speaker: Speaker,
    /// What it asks, as [`Ask`] had it. A question that asks something else is not its own.
    pub parts: Vec<Part>,
}

impl Operation for DialogOpened {
    type Feature = Questions;
    const NAME: &'static str = "dialog-opened";
    type Answer = Opened;
    type Error = DialogError;
}

/// `{ "question": "q-4k2m9x7a…" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    /// The question to [wait](WaitForAnswer) for. Missing when none is known to be that of the dialog, which can then only
    /// be answered where it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<QuestionId>,
}

/// `dialog-ended`: says what the dialog of a question ended with. It ends that question and no other.
///
/// `{ "operation": "dialog-ended", "id": "q-4k2m9x7a…", "speaker": { … },
/// "at": "2026-06-25T13:58:20Z", "ended": { "with": "answer", "reads": [[{ "answers": [1] }]] } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogEnded {
    pub id: QuestionId,
    pub speaker: Speaker,
    /// When it ended, which may be long before a daemon hears it.
    pub at: Timestamp,
    pub ended: EndedWith,
}

/// `{ "with": "answer", "reads": [[{ "answers": [1] }]] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "with", rename_all = "kebab-case")]
pub enum EndedWith {
    Answer {
        /// For each part, every way in which what was answered can be read, the likeliest first: an agent CLI may say it as
        /// text alone.
        reads: Vec<Vec<PartGiven>>,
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
/// was not given yet.
///
/// `{ "operation": "answer", "id": "q-4k2m9x7a…", "given": [{ "answers": [2] }] }`
///
/// One to a question that is over names the answer that it takes the place of, by its moment, and is refused when that is
/// not the last one: `"instead_of": "2026-12-29T14:02:11Z"`. Its agent went on with that one, so it gets this one as mail
/// that has both.
///
/// Its answer is the question as it is then: its agent does not have the answer yet. That it does,
/// [`QuestionsChange::QuestionLeft`](crate::QuestionsChange::QuestionLeft) says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub id: QuestionId,
    /// For each part, in their order.
    pub given: Vec<PartGiven>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead_of: Option<Timestamp>,
}

impl Operation for Answer {
    type Feature = Questions;
    const NAME: &'static str = "answer";
    type Answer = Answered;
    type Error = AnswerError;
}

/// The question that I answered: `{ "is": "open", "question": { … } }`, or `{ "is": "changed", "over": { … } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Answered {
    Open {
        question: Box<OpenQuestion>,
    },
    /// It was over, and has another answer now.
    Changed {
        over: Box<Over>,
    },
    #[serde(other)]
    Unknown,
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
    #[error("`{id}` has another answer than the one that this takes the place of")]
    NotTheLast {
        id: QuestionId,
        /// The one that counts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last: Option<Sent>,
    },
    #[error("what `{id}` was about cannot be undone")]
    Final { id: QuestionId },
    #[error("the session that asked `{id}` has ended")]
    SessionEnded { id: QuestionId },
    #[error("the session that asked `{id}` takes no mail")]
    NoMailbox { id: QuestionId },
    #[error("that does not answer `{id}`: {reason}")]
    NotGiven { id: QuestionId, reason: String },
    /// It ended long ago, and what is kept of it could not be read now.
    #[error("`{id}` could not be read: {reason}")]
    NotRead { id: QuestionId, reason: String },
    #[error("the daemon refused the answer, for a reason that this komrade does not know")]
    #[serde(other)]
    Unknown,
}
