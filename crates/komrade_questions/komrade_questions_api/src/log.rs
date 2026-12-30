use komrade_control_api::Operation;
use komrade_kernel::QuestionId;
use serde::{Deserialize, Serialize};

use crate::{Over, Questions};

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

/// `read-question`: one question of the decision log. It is refused to a session.
///
/// `{ "operation": "read-question", "id": "q-4k2m9x7a…" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadQuestion {
    pub id: QuestionId,
}

impl Operation for ReadQuestion {
    type Feature = Questions;
    const NAME: &'static str = "read-question";
    type Answer = Over;
    type Error = ReadQuestionError;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ReadQuestionError {
    #[error("the decision log is for the user alone")]
    NotYours,
    #[error("`{id}` is not in the decision log")]
    NotInIt { id: QuestionId },
    /// It is over, and what is kept of it is nothing that the daemon reads.
    #[error("`{id}` is in the decision log, and cannot be read: {reason}")]
    Unreadable { id: QuestionId, reason: String },
    #[error("the decision log could not be read: {reason}")]
    NotRead { reason: String },
    #[error("the daemon refused to read it, for a reason that this komrade does not know")]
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
