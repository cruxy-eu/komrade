//! What I send to the messages of the Walkie Talkie in komrade HQ: what I wrote and did not send yet, and
//! sending it once.
//!
//! The app holds one [`Replies`] beside the state of the mail, which says what I did in it with a [`ReplyCommand`] and is
//! handed the [`Drafts`]. It sends nothing itself, and is kept nowhere: a draft is there for as long as its window.
//!
//! A reply is one request, with one number, until the daemon said what became of it. When no answer comes it may have been
//! sent, so the same request goes out again, which the daemon carries out once.
//!
//! | Type | Is |
//! |---|---|
//! | [`Replies`] | The state: [`Replies::handle`] takes a [`RepliesInput`] and returns [`RepliesEvent`]s. |
//! | [`ReplyCommand`] | What I do with a reply, which is all that the mail says. |
//! | [`Drafts`], [`Draft`] | What I have for each message, and how it stands. |
//! | [`Outcome`] | What came of a request. |
//! | [`Came`] | Whether I had let go of it before it was sent. |
//! | [`words`] | What a view says of a draft. |

mod draft;
mod sending;
pub mod words;

pub use draft::{Draft, Drafts, RequestNumber, Standing};
pub use sending::{
    ASKS_AGAIN_AFTER, Came, Outcome, Replies, RepliesEvent, RepliesInput, ReplyCommand,
};
