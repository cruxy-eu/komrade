//! What agents ask of me, as a state machine.
//!
//! [`Questions`] is told what happens as an [`Input`], and says what follows as [`Output`]s. It reads no clock and does no
//! IO: whether an agent still asks, and which ones stand still in their terminals, is a contract, [`Askers`], that whoever
//! hosts it fills and asks.
//!
//! No question is lost: what is not known closes none, and neither does a hook that says nothing any more. What I answered
//! is kept before its agent is given it, and every question that is over is kept for good. Where, is a contract too,
//! [`QuestionStore`], which the feature `memory` fills in memory.
//!
//! | Type | Is |
//! |---|---|
//! | [`Question`], [`OpenQuestion`] | What one agent wants of me and by whom, and how far it is. |
//! | [`Asker`] | The start of an agent in a session, the helper of it that asks, and when it did. |
//! | [`Parts`], [`Part`] | What is asked, each part with its answers to choose from. |
//! | [`Facts`] | What its agent says around it: what waits for it, and whether it can be undone. |
//! | [`Code`], [`CodePiece`] | The code that it is about, with its lines as they were then. |
//! | [`Given`], [`PartGiven`] | An answer: numbers, own words or both, for each part. |
//! | [`Over`], [`How`] | A question that ended, and how. |
//! | [`Change`] | What I said later in the place of an answer that its agent was told. |
//! | [`KeptQuestion`], [`LogPage`] | A question as it is kept, and a part of the decision log. |
//! | [`Letter`], [`Couriers`] | My answer as a message, for an agent whose command is gone, and who brings it. |
//! | [`InTerminal`] | An agent that stands still in its terminal, and of which no question is on the list. |
//! | [`QuestionsEvent`] | What the other features are told, which never says a text. |
//!
//! No `Debug` says what somebody asked or answered.

mod asked;
mod asker;
mod changing;
mod code;
mod given;
mod keeping;
mod kept;
mod letter;
#[cfg(feature = "memory")]
mod memory;
mod questions;

pub use asked::{
    Advice, AnsweredWhere, Asked, Choice, Facts, Line, Part, Parts, PartsError, Pick, QuestionRef,
    Undoing,
};
pub use asker::{
    AgentStart, Asker, Askers, AskersError, InTerminal, SeenInTerminals, Standing, StandsStillOn,
    StillAsks, WantsToRun,
};
pub use changing::{Change, InsteadOf, Reached, Reaches};
pub use code::{
    Code, CodeError, CodeFrom, CodeLines, CodePath, CodePathError, CodePiece, CodePieceError,
};
pub use given::{Given, NotGivenError, OwnWords, OwnWordsError, PartGiven};
pub use keeping::Keeping;
pub use kept::{
    KeptQuestion, KeptQuestionError, LoadedQuestions, LogPage, LogRow, QuestionStore,
    QuestionStoreError, QuestionStores,
};
pub use letter::{Couriers, Letter, LetterId, Mailed, WhichAnswer};
#[cfg(feature = "memory")]
pub use memory::MemoryQuestionStore;
pub use questions::{
    AnswerError, Answered, Ask, AskError, DeleteError, DialogEnded, DialogOpened, EndedWith, How,
    InTheLog, Input, Now, OpenQuestion, Output, Over, Question, Questions, QuestionsConfig,
    QuestionsEvent, Replied, Sent, StandStill, Terminals, Waited, Watched,
};
