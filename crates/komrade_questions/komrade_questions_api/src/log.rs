use komrade_control_api::Operation;
use komrade_kernel::QuestionId;
use serde::{Deserialize, Serialize};

use crate::{OpenQuestion, Over, Questions};

/// `read-log`: the questions of the decision log, the one that ended last first, 50 at most: the last ones, or those that
/// ended before one of them. It is refused to a session.
///
/// `{ "operation": "read-log", "before": "q-4k2m9x7a…" }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadLog {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<QuestionId>,
}

impl Operation for ReadLog {
    type Feature = Questions;
    const NAME: &'static str = "read-log";
    type Answer = LogPage;
    type Error = ReadLogError;
}

/// Questions that follow one another in the log. Each has all that a row shows: the question with its answers, what was
/// answered, when, and who asked, whose address names the workspace.
///
/// `{ "questions": [ … ], "unreadable": [], "older": "q-4k2m9x7a…", "keeping": { "is": "kept" } }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogPage {
    pub questions: Vec<Over>,
    /// Those between them that the daemon keeps and cannot read.
    pub unreadable: Vec<UnreadableQuestion>,
    /// What to read [before](ReadLog::before) for the next ones. Missing when there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older: Option<QuestionId>,
    /// Whether what ended until now is in it.
    pub keeping: Keeping,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadableQuestion {
    pub id: QuestionId,
    pub reason: String,
}

/// Whether what agents ask and what I decide now is kept: `{ "is": "kept" }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Keeping {
    #[default]
    Kept,
    /// It reaches its agent all the same, and is gone when the daemon stops, unless it is kept again before that:
    /// `{ "is": "not-kept", "reason": "the disk is full" }`.
    NotKept { reason: String },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ReadLogError {
    #[error("the decision log is for the user alone")]
    NotYours,
    #[error("`{id}` is not in the decision log")]
    NotInIt { id: QuestionId },
    #[error("the decision log could not be read: {reason}")]
    NotRead { reason: String },
    #[error("the daemon refused to read it, for a reason that this komrade does not know")]
    #[serde(other)]
    Unknown,
}

/// `read-question`: reads one question by its ID, open or over, however long ago. It is refused to a session.
///
/// `{ "operation": "read-question", "id": "q-4k2m9x7a…" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadQuestion {
    pub id: QuestionId,
}

impl Operation for ReadQuestion {
    type Feature = Questions;
    const NAME: &'static str = "read-question";
    type Answer = OneQuestion;
    type Error = ReadQuestionError;
}

/// `{ "is": "open", "question": { … } }`, or `{ "is": "over", "over": { … } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum OneQuestion {
    Open {
        question: Box<OpenQuestion>,
    },
    Over {
        over: Box<Over>,
    },
    /// It is kept, and is nothing that this daemon reads: `{ "is": "unreadable", "reason": "it is damaged" }`.
    Unreadable {
        reason: String,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ReadQuestionError {
    #[error("what agents asked is for the user alone")]
    NotYours,
    #[error("there is no question `{id}`")]
    NoSuchQuestion { id: QuestionId },
    #[error("the decision log could not be read: {reason}")]
    NotRead { reason: String },
    #[error("the daemon refused to read it, for a reason that this komrade does not know")]
    #[serde(other)]
    Unknown,
}

/// `delete-question`: deletes a question that is over, or that cannot be read, with its text, its code and its answers, for good. It is refused to a
/// session. One that was deleted before is deleted again without an error.
///
/// `{ "operation": "delete-question", "id": "q-4k2m9x7a…" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteQuestion {
    pub id: QuestionId,
}

impl Operation for DeleteQuestion {
    type Feature = Questions;
    const NAME: &'static str = "delete-question";
    type Answer = ();
    type Error = DeleteQuestionError;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum DeleteQuestionError {
    #[error("only the user deletes a question")]
    NotYours,
    #[error("there is no question `{id}`")]
    NoSuchQuestion { id: QuestionId },
    #[error("`{id}` is open, and its agent waits for the answer")]
    Open { id: QuestionId },
    /// It may be there or not, and nothing was deleted.
    #[error("the decision log could not be read: {reason}")]
    NotRead { reason: String },
    /// Nobody is shown it any more, and the archive may still have it. The daemon goes on trying for as long as it
    /// runs, and where the archive is damaged only when the question is deleted again.
    #[error("`{id}` may still be in the archive: {reason}")]
    NotYetForGood { id: QuestionId, reason: String },
    #[error("the daemon refused to delete it, for a reason that this komrade does not know")]
    #[serde(other)]
    Unknown,
}
