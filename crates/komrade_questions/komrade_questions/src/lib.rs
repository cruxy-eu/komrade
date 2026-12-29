//! What agents ask of me, as a state machine.
//!
//! [`Questions`] is told what happens as an [`Input`], and says what follows as [`Output`]s. It reads no clock and does no
//! IO: whether an agent still asks, and which ones stand still in their terminals, is a contract, [`Askers`], that whoever
//! hosts it fills and asks.
//!
//! No question is lost: what is not known closes none, and neither does a hook that says nothing any more.
//!
//! | Type | Is |
//! |---|---|
//! | [`Question`], [`OpenQuestion`] | What one agent wants of me and by whom, and how far it is. |
//! | [`Asker`] | The start of an agent in a session, the helper of it that asks, and when it did. |
//! | [`Parts`], [`Part`] | What is asked, each part with its answers to choose from. |
//! | [`Given`], [`PartGiven`] | An answer: numbers, own words or both, for each part. |
//! | [`Over`], [`How`] | A question that ended, and how. |
//! | [`InTerminal`] | An agent that stands still in its terminal, and of which no question is on the list. |
//! | [`QuestionsEvent`] | What the other features are told, which never says a text. |
//!
//! No `Debug` says what somebody asked or answered.

mod asked;
mod asker;
mod given;
mod questions;

pub use asked::{Advice, AnsweredWhere, Asked, Choice, Line, Part, Parts, PartsError, Pick};
pub use asker::{
    AgentStart, Asker, Askers, AskersError, DialogId, InTerminal, SeenInTerminals, StandsStillOn,
    StillAsks,
};
pub use given::{Given, NotGivenError, OwnWords, OwnWordsError, PartGiven};
pub use questions::{
    AnswerError, Ask, AskError, DialogBegan, DialogEnded, EndedWith, How, Input, Now, OpenQuestion,
    Output, Over, Question, Questions, QuestionsConfig, QuestionsEvent, Replied, Sent, StandStill,
    Terminals, Waited, Watched,
};
