//! What agents ask me, as a feature of komrade HQ: the questions that are open, those that are decided, and the one that
//! I am at.
//!
//! `docs/specs/domains/hq.md` describes it, as the Hotline and the Briefing. [`QuestionsState`] is handed what the
//! daemon says is open and what is decided, has them in types of its own, and puts them in their order. The view is the module `ui`, behind the feature `ui`.
//!
//! | Type | Is |
//! |---|---|
//! | [`QuestionsState`] | The state: [`QuestionsState::handle`] takes a [`QuestionsInput`] and returns [`QuestionsEvent`]s. |
//! | [`QuestionsView`], [`RowView`], [`RowIs`] | What the screen shows, as plain values in their order. |
//! | [`Filter`], [`Kept`] | Whether it shows what is open or what is decided, and whether anybody keeps the second. |
//! | [`Shown`], [`QuestionsCommand`], [`COMMANDS`] | Where the screen is, what I do there, and its names and keys. |
//! | [`OpenQuestion`], [`DecidedQuestion`] | A question with how it stands, or with how it ended. |
//! | [`Question`], [`Asked`], [`Part`], [`Facts`], [`Reference`] | What is asked, by whom, and what is known around it. |
//! | [`LogSaid`] | What came of reading the decision log. |
//! | [`CodeIs`], [`CodeSaid`] | Whether the code of a question is there, and what came of reading it. |
//! | [`CodeShows`], [`Sideways`] | How much of it shows, and where it is scrolled to. |
//! | [`Deletion`], [`DeletionAnswer`], [`DeletionOutcome`] | How a question stands that I may delete, what I say when I am asked, and what came of it. |
//! | [`Motion`] | How the question in the Briefing moves. |
//! | [`Turn`], [`Distance`] | A turn of the wheel, or of two fingers, of which one gesture brings one question at most. |
//! | [`Writing`], [`Began`] | What I have for a question and did not answer yet. |
//! | [`MyAnswer`], [`AnswerIs`], [`AnswerOutcome`] | What I answered in this window: it is held for a while, leaves once, and is remembered. |
//! | [`Line`], [`lines()`] | The list from top to bottom, with its headings. |
//! | [`Leaves`] | What did not leave yet, for the line at the bottom of the window. |
//! | [`Saying`] | What I say with one key. |
//! | [`words`] | What the screen says, in words. |
//! | [`fixtures`] | Questions to show without a daemon. |

mod answers;
mod clock;
mod code;
mod commands;
mod deleting;
pub mod fixtures;
mod lines;
mod log;
mod motion;
mod open;
mod question;
mod said;
mod state;
#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;
mod wheel;
pub mod words;
mod writing;

pub use answers::{
    AnswerIs, AnswerOutcome, Holds, LATER_IS, LEAVES_AFTER, LookedUp, MyAnswer, Stands,
    TOO_LATE_FOR,
};
pub use code::{CodeIs, CodeSaid, CodeShows, Sideways};
pub use commands::COMMANDS;
pub use deleting::{Deletion, DeletionAnswer, DeletionOutcome};
pub use komrade_kernel::QuestionId;
pub use komrade_questions_api::{PartGiven, QuestionText, Terminals};
pub use lines::{Line, lines, place_of_the_selected};
pub use log::LogSaid;
pub use motion::{COMES_IN, GOES_BACK_IN, Motion, Side};
pub use question::{
    Advice, AnsweredWhere, Asked, Asker, Change, Choice, DecidedQuestion, Ended, Facts, How,
    ItemId, Kind, OpenQuestion, Part, Pick, Question, Reached, Reference, Sent, Standing, Undoing,
};
pub use said::QuestionsMessage;
pub use state::{
    ANSWERS_REST_FOR, Another, CUT_OFF_IS_SAID_AFTER, CutOff, FINAL_STANDS_FOR, Field, Filter,
    Kept, Leaves, Look, NotKnown, QuestionsCommand, QuestionsEvent, QuestionsInput, QuestionsState,
    QuestionsView, RowIs, RowView, Section, SessionsMessage, Shown, WritingIs,
};
pub use wheel::{Distance, Fingers, Taller, Turn};
pub use writing::{Began, Saying, Writing};
