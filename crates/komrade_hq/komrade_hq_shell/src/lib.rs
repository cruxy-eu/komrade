//! What every feature of komrade HQ shares, and the state that belongs to none of them.
//!
//! `docs/specs/domains/hq.md` describes the app. A feature of it, such as the inbox, is a crate that holds its own
//! state and its own view. This crate is what stands between them: it knows no feature.
//! A feature names the words of this crate to say where its keys work and what its hints are, and the app,
//! `komrade_hq`, hands the [`Shell`] what happens to the window and to its streams.
//!
//! | Type | Is |
//! |---|---|
//! | [`Shell`] | The state of one window that no feature owns: which screen is in front, where the keys are, and how each stream stands. |
//! | [`ShellInput`], [`ShellEffect`] | What reaches that state, and what the app does for it. |
//! | [`ShellCommand`], [`KEYMAP`] | What I do that no feature runs, a refresh, and the keys of it. |
//! | [`Refreshing`], [`REFRESH_SHOWN_FOR`] | Whether a refresh that was asked waits for the sources, and how long it shows so at most. |
//! | [`Screen`] | A screen of the app. There is one. |
//! | [`UnreadCounts`] | Which head of a change counts as unread, which the streams of review are followed with. |
//! | [`SelectedBy`] | Whether I selected a row or the selection came to it by itself. |
//! | [`Stream`], [`Connection`], [`Refusal`] | A live stream that the app follows, the inbox, the sessions or the change that the window looks at, how it stands, and why it did not open. |
//! | [`RowId`], [`ChangeRef`], [`PullRequestRef`], [`FilePath`] | What names a row, a change, a pull request and a file of a change, for whatever one feature tells another. |
//! | [`Focus`] | Where the keys go. |
//! | [`Binding`], [`command_for`] | One key of a feature's keymap, and the command a key runs in one. |
//! | [`Hint`], [`HintKind`], [`in_order`] | Keys that work right now, and the order the window names them in. |
//! | [`SearchMenu`] | The state of a menu that I search by typing. |
//! | [`Toast`], [`ShownToast`] | What the window says for a while in a card over it, and one that is shown. |
//! | [`words`] | What the window says of a stream, and how it writes a moment. |
//!
//! ```
//! use komrade_hq_shell::{Connection, Shell, ShellEffect, ShellInput, Stream};
//!
//! let now = "2026-01-01T09:00:00Z".parse().expect("a moment");
//! let mut shell = Shell::new();
//! let effects = shell.handle(ShellInput::WindowOpened, now);
//!
//! let streams = [Stream::Inbox, Stream::Sessions];
//! assert_eq!(effects, streams.map(ShellEffect::Follow));
//! assert_eq!(shell.connection(Stream::Inbox), Connection::Connecting);
//! ```

mod keymap;
mod menu;
mod names;
mod shell;
mod toasts;
pub mod words;

pub use keymap::{Binding, Focus, Hint, HintKind, command_for, in_order};
pub use menu::SearchMenu;
pub use names::{ChangeRef, FilePath, PullRequestRef, RowId};
pub use shell::{
    Connection, KEYMAP, REFRESH_SHOWN_FOR, Refreshing, Refusal, Screen, SelectedBy, Shell,
    ShellCommand, ShellEffect, ShellInput, Stream, Timestamp, UnreadCounts,
};
pub use toasts::{
    CopyButton, ShownToast, TOASTS_IN_SIGHT, Toast, ToastCommand, ToastId, ToastSubject, ToastTone,
    WARNING_SHOWN_FOR,
};
