//! What agents ask of me over the control plane, as types of its own.
//!
//! | Type | Is |
//! |---|---|
//! | [`Questions`] | The feature, as the types that travel for it. |
//! | [`OpenQuestions`], [`QuestionsChange`] | The live state, which is the whole list, and what one part of it is now. I alone may follow it. |
//! | [`Waiting`] | How much of the list waits for me. It does not travel. |
//! | [`Ask`], [`WaitForAnswer`], [`TookAnswer`], [`DialogOpened`], [`DialogEnded`] | What a session asks for. |
//! | [`Answer`], [`ReadLog`], [`ReadQuestion`], [`DeleteQuestion`] | What I ask for. |
//! | [`LogPage`] | A part of the decision log, which is no part of the live state. |
//! | [`AskedCode`], [`CodePiece`] | The code that a question is about, as it is asked and as it is told. |
//! | [`Question`], [`Part`], [`PartGiven`] | What is asked, and an answer: numbers, own words or both, for each part. |
//!
//! A later version says more than this one knows. Each choice that may get another case has an `Unknown`, so the rest is
//! read all the same.

mod code;
mod dialog;
mod list;
mod log;
mod operation;
mod question;
mod waiting;

pub use code::{AskedCode, CodeFrom, CodeLines, CodePiece, CodePlace, CodeShown};
pub use dialog::{LeftDialog, question_of_dialog};
pub use list::{InTerminal, OpenQuestions, QuestionsChange, StandsStillOn, Terminals};
pub use log::{
    DeleteQuestion, DeleteQuestionError, Keeping, LogPage, OneQuestion, ReadLog, ReadLogError,
    ReadQuestion, ReadQuestionError, UnreadableQuestion,
};
pub use operation::{
    Answer, AnswerError, Answered, Ask, AskError, DialogEnded, DialogError, DialogOpened,
    EndedWith, FindQuestion, FindQuestionError, Found, Opened, QuestionsOperation, Speaker,
    TookAnswer, TookAnswerError, WaitForAnswer, WaitForAnswerError, Waited,
};
pub use question::{
    Advice, AnsweredWhere, Asked, Asker, Change, Choice, Facts, How, OpenQuestion, Over, Part,
    PartGiven, Pick, Question, QuestionRef, QuestionText, Reached, Sent, Standing, Undoing,
};
pub use waiting::Waiting;

use komrade_control_api::Feature;

pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// What agents ask of me, as a feature of the control plane: `/api/questions/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Questions;

impl Feature for Questions {
    const NAME: &'static str = "questions";
    type Operation = QuestionsOperation;
    type State = OpenQuestions;
    type Change = QuestionsChange;
}
