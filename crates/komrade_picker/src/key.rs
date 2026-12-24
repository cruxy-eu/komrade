//! The keys that the picker knows.

/// A key that was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    /// Ctrl-C, which quits from everywhere.
    Interrupt,
    Enter,
    Esc,
    Backspace,
    Up,
    Down,
    /// Any other one, which does nothing but take the last message away.
    Other,
}
