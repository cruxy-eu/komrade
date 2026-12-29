//! The Walkie Talkie, as a feature of komrade HQ: the safehouses I am in, those of a workspace, the one that is open, and
//! what waits for me.
//!
//! `docs/specs/domains/hq.md` describes it. [`MailState`] holds my mailbox as the daemon says it, and a list of
//! safehouses for the place and for the tab of each workspace, with the messages of the selected one. It sends nothing and
//! asks nobody: what has to be followed, asked or told is an event, which the app carries out.
//!
//! | Type | Is |
//! |---|---|
//! | [`MailState`] | The state: [`MailState::handle`] takes a [`MailInput`] and returns [`MailEvent`]s. |
//! | [`MailCommand`] | What I do in the list that is in sight. |
//! | [`Shown`] | Where mail is in sight: in the place, or in the tab of a workspace. |
//! | [`Filter`], [`Within`] | Which safehouses a list has: by what is left for me in them, and by the switch of factories. |
//! | [`ScopeSaid`], [`NoAnswer`] | What the stream of some messages said, and why a question has no answer. |
//! | [`QuestionId`] | Which question an answer is for. |
//! | [`Attention`] | Whether I look at the window: what is behind another one is not read. |
//! | [`MailView`], [`ListView`], [`RowView`], [`OpenView`] | What the window shows, as plain values. |
//! | [`fixtures`] | Mail to show without a daemon. |
//! | [`Contact`] | Whether the messages of the open safehouse are as the daemon has them. |

pub mod fixtures;
mod list;
mod reading;
mod state;
mod view;

pub use list::{Filter, Within};
pub use reading::QuestionId;
pub use state::{
    Attention, MailCommand, MailEvent, MailInput, MailMessage, MailState, NoAnswer, ScopeSaid,
};
pub use view::{Contact, Empty, FilterView, ListView, MailView, Older, OpenView, RowView, Shown};
