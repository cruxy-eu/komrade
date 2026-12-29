//! The Walkie Talkie, as a feature of komrade HQ: the safehouses I am in, those of a workspace, the one that is open, and
//! what waits for me.
//!
//! `docs/specs/domains/hq.md` describes it. [`MailState`] holds my mailbox as the daemon says it, and a list of
//! safehouses for the place and for the tab of each workspace, with the messages of the selected one. It sends nothing and
//! asks nobody: what has to be followed, asked or told is an event, which the app carries out. What I choose and write is
//! an event too: the app holds it in `komrade_hq_replies`, for every feature, and hands it back.
//!
//! | Type | Is |
//! |---|---|
//! | [`MailState`] | The state: [`MailState::handle`] takes a [`MailInput`] and returns [`MailEvent`]s. |
//! | [`MailCommand`] | What I do in the list that is in sight. |
//! | [`Shown`] | Where mail is in sight: in the place, or in the tab of a workspace. |
//! | [`Filter`] | Which safehouses a list has, by what is left for me in them. |
//! | [`ScopeSaid`], [`NoAnswer`] | What the stream of some messages said, and why a question has no answer. |
//! | [`QuestionId`] | Which question an answer is for. |
//! | [`MailView`], [`ListView`], [`RowView`], [`OpenView`] | What the window shows, as plain values. |
//! | [`ReplyView`], [`ReplyIs`], [`Over`], [`ReplyAt`], [`ReplyTo`] | What I can send to a message, and where the keys are. |
//! | [`Names`] | What those who take part are called, as short as tells them apart. |
//! | [`talk`] | Which messages go on from the one before, what is said over the others, and what of a text is code. |
//! | [`COMMANDS`], [`FIELD_KEYS`] | The commands of the mail by their names, with their keys and when each can be done, and the keys that leave its search field. |
//! | [`is_whole`] | Whether a message is in sight, by its place on the screen. |
//! | [`OpensAt`] | Where the messages of a safehouse are scrolled to when it opens. |
//! | [`words`] | What the view says in words. |
//! | [`fixtures`] | Mail to show without a daemon. |
//! | [`Contact`] | Whether the messages of the open safehouse are as the daemon has them. |

mod answering;
mod commands;
pub mod fixtures;
mod list;
mod names;
mod reading;
mod state;
pub mod talk;
#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;
mod view;
pub mod words;

pub use answering::{Brings, ReplyTo};
pub use commands::{COMMANDS, FIELD_KEYS};
pub use list::Filter;
pub use names::Names;
pub use reading::{QuestionId, is_whole};
pub use state::{MailCommand, MailEvent, MailInput, MailMessage, MailState, NoAnswer, ScopeSaid};
pub use view::{
    AsksView, Contact, Empty, FilterView, ListView, MailView, Older, OpenView, OpensAt, Over,
    ReplyAt, ReplyIs, ReplyView, RowView, Shown,
};
