//! A typed client of what agents ask of me on the control plane: the list, an answer, the decision log, and what a hook says
//! and waits for.
//!
//! It re-exports the types of `komrade_questions_api` that its methods name, so its callers depend on it alone.
//!
//! # IO
//!
//! It does none of its own: it calls `komrade_control_client`.

use komrade_control_client::{ControlClient, LiveStream, SendError, StreamError};

pub use komrade_kernel::{QuestionId, QuestionIdError};
pub use komrade_questions_api::{
    Advice, Answer, AnswerError, Answered, AnsweredWhere, Ask, AskError, Asked, AskedCode, Asker,
    Change, Choice, CodeFrom, CodeLines, CodePiece, CodePlace, CodeShown, DeleteQuestion,
    DeleteQuestionError, DialogEnded, DialogError, DialogOpened, EndedWith, Facts, FindQuestion,
    FindQuestionError, Found, How, InTerminal, Keeping, LeftDialog, LogPage, OneQuestion,
    OpenQuestion, OpenQuestions, Opened, Over, Part, PartGiven, Pick, Question, QuestionRef,
    QuestionText, Questions, QuestionsChange, Reached, ReadLog, ReadLogError, ReadQuestion,
    ReadQuestionError, Sent, Speaker, Standing, StandsStillOn, Terminals, Timestamp, TookAnswer,
    TookAnswerError, Undoing, UnreadableQuestion, WaitForAnswer, WaitForAnswerError, Waited,
    Waiting, question_of_dialog,
};

/// A client of the questions, over a client of the control plane. A clone shares its connections.
///
/// The outer error of each operation is that the daemon gave no answer of its own, as [`ControlClient::send`] says.
#[derive(Debug, Clone)]
pub struct QuestionsClient {
    control: ControlClient,
}

impl QuestionsClient {
    pub fn new(control: ControlClient) -> Self {
        Self { control }
    }

    /// Follows the list: all of it first, and then each change.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow`] says.
    pub async fn follow(&self) -> Result<LiveStream<Questions>, StreamError> {
        let stream = self.control.follow().await;
        stream.map_err(|error| (*error).clone())
    }

    /// The list as it is now.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::snapshot`] says.
    pub async fn list(&self) -> Result<OpenQuestions, StreamError> {
        let list = self.control.snapshot::<Questions>().await;
        list.map_err(|error| (*error).clone())
    }

    /// Answers a question. Its agent has the answer once [the list](Self::follow) says that the question left, or that the
    /// answer that takes the place of another one [reached its session](Reached::ItsSession).
    ///
    /// # Errors
    ///
    /// The inner error when the answer was not taken.
    pub async fn answer(&self, answer: Answer) -> Result<Result<Answered, AnswerError>, SendError> {
        let answered = self.control.send(answer).await;
        answered.map_err(|error| (*error).clone())
    }

    /// The question `id`, open or over, however long ago.
    ///
    /// # Errors
    ///
    /// The inner error when there is none, or it was not read.
    pub async fn read_question(
        &self,
        id: QuestionId,
    ) -> Result<Result<OneQuestion, ReadQuestionError>, SendError> {
        let read = self.control.send(ReadQuestion { id }).await;
        read.map_err(|error| (*error).clone())
    }

    /// Deletes the question `id`, which is over, for good.
    ///
    /// # Errors
    ///
    /// The inner error when it was not deleted, or not for good yet.
    pub async fn delete_question(
        &self,
        id: QuestionId,
    ) -> Result<Result<(), DeleteQuestionError>, SendError> {
        let deleted = self.control.send(DeleteQuestion { id }).await;
        deleted.map_err(|error| (*error).clone())
    }

    /// The questions of the decision log, the one that ended last first: the last ones, or those before the one that `read`
    /// names. What the answer names as [older](LogPage::older) is where the next ones are.
    ///
    /// # Errors
    ///
    /// The inner error when the log was not read.
    pub async fn read_log(
        &self,
        read: ReadLog,
    ) -> Result<Result<LogPage, ReadLogError>, SendError> {
        let page = self.control.send(read).await;
        page.map_err(|error| (*error).clone())
    }

    /// Asks as the session whose token the client has.
    ///
    /// # Errors
    ///
    /// The inner error when the question was not taken.
    pub async fn ask(&self, ask: Ask) -> Result<Result<(), AskError>, SendError> {
        let asked = self.control.send(ask).await;
        asked.map_err(|error| (*error).clone())
    }

    /// Waits for the answer to a question of its own, 20 seconds at most.
    ///
    /// # Errors
    ///
    /// The inner error when the client has no session.
    pub async fn wait_for_answer(
        &self,
        id: QuestionId,
    ) -> Result<Result<Waited, WaitForAnswerError>, SendError> {
        let waited = self.control.send(WaitForAnswer { id }).await;
        waited.map_err(|error| (*error).clone())
    }

    /// Which questions of its own the session means by `typed`, the beginning of an ID.
    ///
    /// # Errors
    ///
    /// The inner error when the client has no session.
    pub async fn find_question(
        &self,
        typed: String,
    ) -> Result<Result<Found, FindQuestionError>, SendError> {
        let found = self.control.send(FindQuestion { typed }).await;
        found.map_err(|error| (*error).clone())
    }

    /// Says that the answer to a question of its own arrived, which ends it.
    ///
    /// # Errors
    ///
    /// The inner error when the client has no session.
    pub async fn took_answer(
        &self,
        id: QuestionId,
    ) -> Result<Result<(), TookAnswerError>, SendError> {
        let took = self.control.send(TookAnswer { id }).await;
        took.map_err(|error| (*error).clone())
    }

    /// Says that a dialog opened and waits for me, and asks which question is its own.
    ///
    /// # Errors
    ///
    /// The inner error when it was not taken.
    pub async fn dialog_opened(
        &self,
        opened: DialogOpened,
    ) -> Result<Result<Opened, DialogError>, SendError> {
        let taken = self.control.send(opened).await;
        taken.map_err(|error| (*error).clone())
    }

    /// Says what a dialog ended with.
    ///
    /// # Errors
    ///
    /// The inner error when it was not taken.
    pub async fn dialog_ended(
        &self,
        ended: DialogEnded,
    ) -> Result<Result<(), DialogError>, SendError> {
        let taken = self.control.send(ended).await;
        taken.map_err(|error| (*error).clone())
    }
}
