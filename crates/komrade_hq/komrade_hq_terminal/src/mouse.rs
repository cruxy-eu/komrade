//! What I do with the mouse over a terminal, and its reports to the program.

use crate::keys::Modifiers;
use crate::modes::{Modes, MouseEncoding};
use crate::view::Place;

/// Something the mouse did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseInput {
    pub did: MouseDid,
    pub at: Pointed,
    pub modifiers: Modifiers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseDid {
    /// A button went down, for the `clicks`th time in a row.
    Pressed {
        button: MouseButton,
        clicks: usize,
    },
    Released {
        button: MouseButton,
    },
    Moved,
    /// The wheel or the trackpad went `rows` up, or down when it is less than nothing.
    Scrolled {
        rows: i32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

/// Where the mouse points: a cell, and the half of it. A place beyond the grid is its nearest cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pointed {
    pub place: Place,
    pub half: Half,
}

/// A selection starts or ends between two cells: the half says before or after the one that is pointed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Half {
    Left,
    Right,
}

/// What a report says of the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reported {
    Pressed(MouseButton),
    Released(MouseButton),
    /// It moved, with this button down.
    Moved(Option<MouseButton>),
    WheelUp,
    WheelDown,
}

fn number(button: MouseButton) -> u16 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    }
}

/// The bytes that report `what` at `at`, or none when the encoding cannot say it.
pub(crate) fn report(what: Reported, at: Place, held: Modifiers, modes: Modes) -> Vec<u8> {
    const NO_BUTTON: u16 = 3;
    const MOVED: u16 = 32;
    let button = match what {
        // The older encodings do not say which button it was.
        Reported::Released(_) if modes.mouse_encoding != MouseEncoding::Sgr => NO_BUTTON,
        Reported::Pressed(button) | Reported::Released(button) => number(button),
        Reported::Moved(button) => MOVED + button.map_or(NO_BUTTON, number),
        Reported::WheelUp => 64,
        Reported::WheelDown => 65,
    };
    let code = button
        + 4 * u16::from(held.shift)
        + 8 * u16::from(held.option)
        + 16 * u16::from(held.control);
    let (column, row) = (at.column + 1, at.row + 1);
    let numbers = [usize::from(code) + 32, column + 32, row + 32];
    match modes.mouse_encoding {
        MouseEncoding::Sgr => {
            let end = match what {
                Reported::Released(_) => 'm',
                _ => 'M',
            };
            format!("\x1b[<{code};{column};{row}{end}").into_bytes()
        }
        MouseEncoding::Bytes => {
            let numbers: Option<Vec<u8>> = numbers.iter().map(|n| u8::try_from(*n).ok()).collect();
            numbers.map_or_else(Vec::new, |numbers| [b"\x1b[M", numbers.as_slice()].concat())
        }
        MouseEncoding::Utf8 => {
            let numbers: Option<String> = numbers
                .iter()
                .map(|n| {
                    u32::try_from(*n)
                        .ok()
                        .filter(|n| *n < 0x800)
                        .and_then(char::from_u32)
                })
                .collect();
            numbers.map_or_else(Vec::new, |numbers| format!("\x1b[M{numbers}").into_bytes())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(row: usize, column: usize) -> Place {
        Place { row, column }
    }

    fn said(what: Reported, at: Place, encoding: MouseEncoding) -> Vec<u8> {
        let modes = Modes {
            mouse_encoding: encoding,
            ..Modes::default()
        };
        report(what, at, Modifiers::default(), modes)
    }

    #[test]
    fn a_report_counts_from_one_and_says_which_button_was_let_go() {
        let sgr = |what| said(what, at(4, 9), MouseEncoding::Sgr);
        assert_eq!(sgr(Reported::Pressed(MouseButton::Left)), b"\x1b[<0;10;5M");
        assert_eq!(
            sgr(Reported::Released(MouseButton::Right)),
            b"\x1b[<2;10;5m"
        );
        assert_eq!(
            sgr(Reported::Moved(Some(MouseButton::Left))),
            b"\x1b[<32;10;5M"
        );
        assert_eq!(sgr(Reported::Moved(None)), b"\x1b[<35;10;5M");
        assert_eq!(sgr(Reported::WheelDown), b"\x1b[<65;10;5M");
    }

    #[test]
    fn a_report_says_what_is_held() {
        let modes = Modes {
            mouse_encoding: MouseEncoding::Sgr,
            ..Modes::default()
        };
        let held = Modifiers {
            option: true,
            control: true,
            ..Modifiers::default()
        };
        assert_eq!(
            report(Reported::WheelUp, at(0, 0), held, modes),
            b"\x1b[<88;1;1M"
        );
    }

    #[test]
    fn an_older_encoding_says_nothing_of_a_cell_it_has_no_number_for() {
        let press = Reported::Pressed(MouseButton::Left);
        let bytes = MouseEncoding::Bytes;
        assert_eq!(said(press, at(0, 0), bytes), b"\x1b[M !!");
        assert_eq!(
            said(Reported::Released(MouseButton::Left), at(0, 0), bytes),
            b"\x1b[M#!!"
        );
        assert_eq!(said(press, at(0, 222), bytes), b"\x1b[M \xff!");
        assert_eq!(said(press, at(0, 223), bytes), b"");
        assert_eq!(
            said(press, at(0, 223), MouseEncoding::Utf8),
            "\x1b[M \u{100}!".as_bytes()
        );
    }
}
