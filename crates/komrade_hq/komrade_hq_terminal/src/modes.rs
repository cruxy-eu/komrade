//! What the program in a terminal asked for of the keys, the mouse and a paste.

/// How the program wants what I do to be written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Modes {
    /// The arrows, Home and End are written as an application wants them.
    pub application_cursor: bool,
    /// A paste has a mark before and after it.
    pub bracketed_paste: bool,
    /// The program wants to know when the keys come to the terminal and when they leave.
    pub focus_reports: bool,
    /// A wheel is arrows, for a program that has the whole screen and no use for the mouse.
    pub wheel_is_arrows: bool,
    /// What of the mouse it wants to know. With nothing, the mouse is mine and selects.
    pub mouse: Option<MouseReports>,
    pub mouse_encoding: MouseEncoding,
}

/// What of the mouse the program wants to know, each with what is before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum MouseReports {
    Buttons,
    /// Also where it moves while a button is down.
    Drags,
    /// Also where it moves with none.
    Moves,
}

/// How a report of the mouse is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MouseEncoding {
    /// One byte for each number, which ends at column 223.
    #[default]
    Bytes,
    /// One character for each number, which ends at column 2015.
    Utf8,
    /// Decimal numbers.
    Sgr,
}
