//! A typed client of what agents ask of me on the control plane: the list, an answer, and what a hook says and waits for.
//!
//! It re-exports the types of `komrade_questions_api` that its methods name, so its callers depend on it alone.
//!
//! # IO
//!
//! It does none of its own: it calls `komrade_control_client`.

use komrade_control_client::{ControlClient, LiveStream, SendError, StreamError};

pub use komrade_kernel::{QuestionId, QuestionIdError};
pub use komrade_questions_api::{
    Answer, AnswerError, AnsweredWhere, Ask, AskError, AskTaken, Asked, Asker, Choice, DialogBegan,
    DialogEnded, DialogError, EndedWith, How, InTerminal, OpenQuestion, OpenQuestions, Over, Part,
    PartGiven, Pick, Question, QuestionText, Questions, QuestionsChange, Sent, Speaker,
    StandsStillOn, Terminals, Timestamp, WaitForAnswer, WaitForAnswerError, Waited,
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

    /// Answers a question. Its agent has the answer once [the list](Self::follow) says that the question left.
    ///
    /// # Errors
    ///
    /// The inner error when the answer was not taken.
    pub async fn answer(
        &self,
        answer: Answer,
    ) -> Result<Result<OpenQuestion, AnswerError>, SendError> {
        let answered = self.control.send(answer).await;
        answered.map_err(|error| (*error).clone())
    }

    /// Asks as the session whose token the client has.
    ///
    /// # Errors
    ///
    /// The inner error when the question was not taken.
    pub async fn ask(&self, ask: Ask) -> Result<Result<AskTaken, AskError>, SendError> {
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

    /// Says that a dialog began, before its question is asked.
    ///
    /// # Errors
    ///
    /// The inner error when it was not taken.
    pub async fn dialog_began(
        &self,
        began: DialogBegan,
    ) -> Result<Result<(), DialogError>, SendError> {
        let taken = self.control.send(began).await;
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
