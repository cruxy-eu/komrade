//! The terminal of a session, as a feature of komrade HQ.
//!
//! `docs/specs/domains/hq.md` describes the app, and `docs/specs/architecture/fleet.md` how HQ is one more client of
//! tmux. [`TerminalState`] is told which sessions are in sight, each in a pane, and which one I am at. It attaches to each, reads
//! what its terminal writes, and turns what I do into the bytes that the session gets. It stays attached to one that is not
//! in sight any more. What the window shows is its [`TerminalsView`]: for each one in sight a grid of cells with the colours
//! to draw. It names no other feature, and knows nothing of tmux's daemon: bytes, sizes and ends
//! are types of its own, which the app maps to those of the stream.
//!
//! | Type | Is |
//! |---|---|
//! | [`TerminalState`] | The state: [`TerminalState::handle`] takes a [`TerminalInput`] and returns [`TerminalEvent`]s. |
//! | [`AttachId`], [`StreamSaid`] | One attach to a session, and what its stream says. |
//! | [`TerminalConfig`], [`OptionKey`] | How long a session is in sight before it is attached to, what the option key does, the colours, and how large the text is at the start. |
//! | [`Palette`], [`Rgb`] | The colours that a program means by a number, and that it is told when it asks. |
//! | [`Size`], [`SizeWeight`] | How many cells there are, and whether the session gets that size: it does while it is shown and the window is in front. |
//! | [`KeyPress`], [`Key`], [`Modifiers`] | A key that I pressed. |
//! | [`MouseInput`], [`MouseDid`], [`Pointed`] | What the mouse did, and where. |
//! | [`TerminalCommand`], [`COMMANDS`] | What I do that is no key for the session, with its names and its keys. |
//! | [`TerminalsView`], [`ShownTerminal`], [`Stand`], [`End`] | What the window shows, and how the stream stands. |
//! | [`Screen`], [`Row`], [`Cell`], [`Cursor`], [`Selected`] | The grid. |
//! | `ui` | The view, drawn with gpui, behind the feature `ui` and on macOS alone. |
//! | [`words`] | What the window says of a terminal that is not live. |
//! | [`fixtures`] | Sessions to show without a daemon. |
//!
//! ```
//! use komrade_hq_terminal::{Size, fixtures::Fixture};
//!
//! let now = "2026-01-01T09:00:00Z".parse().expect("a moment");
//! let size = Size::new(80, 24).expect("a size");
//! let state = Fixture::Shell.state(size, now);
//!
//! let terminal = state.view().mine().expect("I am at the session");
//! assert_eq!(terminal.screen.rows[1].text(), "❯ cargo check");
//! ```
//!
//! # Many bytes
//!
//! The rows are drawn once for each input, whatever number of bytes it brings, and a row that did not change is the
//! same `Arc` as before. So the app hands over what waits on the stream as one input before each frame, and a build
//! that writes a million lines costs the view one screen a frame.
//!
//! # Focus
//!
//! A program that wants to know whether it has the focus is told by tmux, which the attach tells as the weight of
//! the size changes. Nothing is written to it from here.
//!
//! # IO
//!
//! This crate is sans-IO without its feature `ui`. The emulator that it is built on can run a process, and is only used for its grid and its
//! parser: the clock that it would ask is [`TerminalEvent::WakeAt`] here.

mod colour;
mod commands;
mod emulator;
pub mod fixtures;
mod keys;
mod modes;
mod mouse;
mod size;
mod state;
#[cfg(any(test, all(feature = "ui", target_os = "macos")))]
mod symbols;
#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;
mod view;
pub mod words;

pub use colour::{Palette, Rgb};
pub use commands::COMMANDS;
pub use keys::{Key, KeyPress, Modifiers, OptionKey};
pub use mouse::{Half, MouseButton, MouseDid, MouseInput, Pointed};
pub use size::{Size, SizeError, SizeWeight};
pub use state::{
    AttachId, KeysAt, StreamSaid, TerminalCommand, TerminalConfig, TerminalEvent, TerminalInput,
    TerminalState, WhenDown,
};
pub use view::{
    Cell, Cursor, CursorShape, End, Place, Row, Screen, Selected, ShownTerminal, Stand, Style,
    TerminalsView, Underline, UnderlineShape, Width,
};
