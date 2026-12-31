//! The terminal of a session, as a subject whose stream carries bytes both ways.

use komrade_control_api::ByteSubject;
use komrade_kernel::SessionId;
use serde::{Deserialize, Serialize};

use crate::Sessions;

/// The terminal of one session: `/api/sessions/subjects/terminal/bytes?id=a1b2c3d4`.
///
/// What comes out is what an xterm draws, and what goes in is what one sends for my keys. Each follower is one more
/// client of the terminal, with a [view](TerminalView) of its own, and following again draws the whole screen anew.
/// Letting go of it ends nothing.
///
/// A terminal that does not run is not started for a follower: it [ended](TerminalEnd::SessionEnded).
/// [`StartTerminal`](crate::StartTerminal) starts it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionTerminal;

impl ByteSubject for SessionTerminal {
    type Feature = Sessions;
    const KIND: &'static str = "terminal";
    type Name = SessionTerminalName;
    type View = TerminalView;
    type End = TerminalEnd;
}

/// What names the terminal of a session: `?id=a1b2c3d4`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionTerminalName {
    pub id: SessionId,
}

/// How one follower looks at a terminal: `{ "columns": 120, "rows": 40, "sizing": "fits" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalView {
    #[serde(flatten)]
    pub size: TerminalSize,
    pub sizing: Sizing,
}

/// How many cells a terminal is drawn in: at least one column and one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Cells", into = "Cells")]
pub struct TerminalSize {
    columns: u16,
    rows: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a terminal has at least one column and one row, and not `{columns}` by `{rows}`")]
pub struct TerminalSizeError {
    pub columns: u16,
    pub rows: u16,
}

impl TerminalSize {
    pub const fn new(columns: u16, rows: u16) -> Result<Self, TerminalSizeError> {
        if columns == 0 || rows == 0 {
            return Err(TerminalSizeError { columns, rows });
        }
        Ok(Self { columns, rows })
    }

    pub const fn columns(self) -> u16 {
        self.columns
    }

    pub const fn rows(self) -> u16 {
        self.rows
    }
}

/// The form in which a [`TerminalSize`] travels.
#[derive(Serialize, Deserialize)]
struct Cells {
    columns: u16,
    rows: u16,
}

impl TryFrom<Cells> for TerminalSize {
    type Error = TerminalSizeError;

    fn try_from(Cells { columns, rows }: Cells) -> Result<Self, Self::Error> {
        Self::new(columns, rows)
    }
}

impl From<TerminalSize> for Cells {
    fn from(TerminalSize { columns, rows }: TerminalSize) -> Self {
        Self { columns, rows }
    }
}

/// Whether the size of a follower counts for the terminal, which has one size for everyone who shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sizing {
    /// The terminal fits this follower, until I use another client that shows it. For the window that I am in.
    /// A view with another size takes the size back from that client, and so does the same view said again.
    /// So a window that I am not in says [`GivesWay`](Self::GivesWay).
    Fits,
    /// The size gives way to that of my terminal windows, and the terminal is drawn cut off, or with room to spare.
    /// While none is open, it fits this follower after all.
    GivesWay,
}

/// Why nothing comes from a terminal any more: `{ "kind": "not-shown", "reason": "…" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum TerminalEnd {
    /// The terminal of the session ended, or it did not run.
    SessionEnded,
    /// This follower was detached, or sent to another terminal, from inside this one or by a script. The session goes on.
    Detached,
    /// The terminal could not be shown, or not any longer. The session may go on.
    NotShown {
        reason: String,
        /// Default: [`ForGood`](Lasts::ForGood).
        #[serde(default)]
        lasts: Lasts,
    },
}

/// How long a terminal cannot be shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lasts {
    /// It passes by itself, as when tmux does not answer in time: whoever follows the terminal may try again.
    ForNow,
    /// Nobody knows that it passes by itself: tmux is not installed, or the terminal was shown and broke off.
    #[default]
    ForGood,
}
