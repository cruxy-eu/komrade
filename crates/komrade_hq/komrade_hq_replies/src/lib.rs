//! What I send to the messages of the Walkie Talkie in komrade HQ: what I chose and wrote and did not send yet, and
//! sending it once.
//!
//! No feature owns it. The app holds one [`Replies`], a feature says what I did in it with a [`ReplyCommand`], and every
//! feature that shows messages is handed the [`Drafts`]: what I began in one is there in the other, and what I sent in one
//! is sent in both. It knows no feature, sends nothing itself, and is kept nowhere: a draft is there for as long as its
//! window.
//!
//! An answer may be held for a while before it leaves, and I can take it back until then. It leaves only while my mailbox
//! is heard and it is known that its question still waits; what else became of the question decides what becomes of it.
//!
//! A reply is one request, with one number, until the daemon said what became of it. When no answer comes it may have been
//! sent, so the same request goes out again, which the daemon carries out once.
//!
//! | Type | Is |
//! |---|---|
//! | [`Replies`] | The state: [`Replies::handle`] takes a [`RepliesInput`] and returns [`RepliesEvent`]s. |
//! | [`ReplyCommand`] | What I do with a reply, which is all that a feature says. |
//! | [`Drafts`], [`Draft`] | What I have for each message, and how it stands. |
//! | [`Leaves`], [`Holds`] | When a reply leaves, and what one is held for. |
//! | [`Questions`], [`Became`] | What my mailbox says of the questions to me, and what became of one. |
//! | [`Outcome`] | What came of a request. |
//! | [`Answers`] | What I answered to the questions of agents, a state of its own: [`AnswerCommand`], [`AnswersInput`], [`AnswersEvent`]. |
//! | [`MyAnswers`], [`MyAnswer`] | Those answers, and how each stands. |
//! | [`QuestionId`], [`Given`], [`QuestionText`] | What names such a question, and an answer to it. |
//! | [`Came`] | Whether somebody else answered the question before me. |
//! | [`words`] | What a view says of a draft. |

mod answers;
mod draft;
mod held;
mod question;
mod replies;
pub mod words;

pub use answers::{
    AnswerCommand, AnswerIs, AnswerOutcome, Answers, AnswersEvent, AnswersInput, LATER_IS,
    MyAnswer, MyAnswers,
};
pub use draft::{ChosenOption, Draft, Drafts, RequestNumber, Standing};
pub use held::{Became, Holds, LEAVES_AFTER, Leaves, Questions};
pub use question::{Given, QuestionId, QuestionText};
pub use replies::{
    ASKS_AGAIN_AFTER, Came, Outcome, Replies, RepliesEvent, RepliesInput, ReplyCommand,
};
