//! What a key and a paste are as bytes.
//!
//! # Shift and Enter
//!
//! `⇧⏎` is written as `ESC CR`, which is also what `⌥⏎` is. The program that HQ talks to is tmux, which passes a key on
//! to the program in its pane, and this is what tmux 3.8 makes of the ways to write `⇧⏎`:
//!
//! | tmux gets | `extended-keys off`, its default | `on`, and the program asked for it |
//! |---|---|---|
//! | `CSI 13;2u` or `CSI 27;2;13~` | `CR`: the shift is gone, and the line is sent | `CSI 27;2;13~` |
//! | `ESC CR` | `ESC CR` | `CSI 27;3;13~` |
//!
//! So `ESC CR` alone reaches the program as something else than `⏎` whatever the configuration of tmux is, and Claude
//! Code starts a new line for it, as it does for `⌥⏎`.
//!
//! The cost: no program can tell `⇧⏎` from `⌥⏎`.
//!
//! tmux asks its terminal for longer forms of the keys with xterm's `modifyOtherKeys` alone, never with kitty's
//! protocol. Neither is answered here: every key is written as terminals always did.

use crate::modes::Modes;

/// What the option key does with a character.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OptionKey {
    /// It types the character that my keyboard has there: `\`, `[` and `|` are behind it on a French and a German one.
    /// `esc` before a key does what Meta does.
    #[default]
    TypesACharacter,
    /// It is Meta: the character without it, with an `ESC` before it.
    IsMeta,
}

/// A key that I pressed, or that goes on while I hold it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPress {
    pub key: Key,
    pub modifiers: Modifiers,
    /// What it types on my keyboard, with shift and option in it. A key that starts an accent types nothing yet.
    /// With control it is said for a key with option alone: it may be `\` or `[` that is behind it.
    pub text: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub option: bool,
    pub command: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A key that types, by its character with no modifier.
    Character(char),
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Insert,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    /// `F1` to `F12`.
    Function(u8),
}

impl Key {
    /// The key that gpui calls `name`, or none for one that a terminal has no bytes for.
    pub fn named(name: &str) -> Option<Self> {
        let key = match name {
            "enter" => Self::Enter,
            "tab" => Self::Tab,
            "escape" => Self::Escape,
            "backspace" => Self::Backspace,
            "delete" => Self::Delete,
            "insert" => Self::Insert,
            "up" => Self::Up,
            "down" => Self::Down,
            "left" => Self::Left,
            "right" => Self::Right,
            "home" => Self::Home,
            "end" => Self::End,
            "pageup" => Self::PageUp,
            "pagedown" => Self::PageDown,
            "space" => Self::Character(' '),
            _ => {
                let mut characters = name.chars();
                match (characters.next()?, characters.as_str()) {
                    (character, "") => Self::Character(character),
                    ('f', number) => {
                        Self::Function(number.parse().ok().filter(|n| (1..=12).contains(n))?)
                    }
                    _ => return None,
                }
            }
        };
        Some(key)
    }
}

/// How a key that types nothing is written.
enum Written {
    /// `CSI` and a letter, or `SS3` and the letter in an application's mode.
    Cursor(char),
    /// `SS3` and a letter.
    Function(char),
    /// `CSI`, a number and `~`.
    Numbered(u8),
}

/// The bytes of `press`. A key with `⌘` is HQ's, and has none.
pub(crate) fn bytes(press: &KeyPress, modes: Modes, option: OptionKey) -> Vec<u8> {
    let Modifiers {
        shift,
        control,
        option: with_option,
        command,
    } = press.modifiers;
    if command {
        return Vec::new();
    }
    let meta = |rest: &[u8]| {
        let mut bytes = Vec::from(if with_option { "\x1b" } else { "" });
        bytes.extend(rest);
        bytes
    };
    let written = match press.key {
        Key::Character(character) => return typed(character, press, option),
        Key::Enter if shift || with_option => return b"\x1b\r".to_vec(),
        Key::Enter => return b"\r".to_vec(),
        Key::Tab if shift => return b"\x1b[Z".to_vec(),
        Key::Tab => return meta(b"\t"),
        Key::Escape => return meta(b"\x1b"),
        Key::Backspace if control => return meta(b"\x08"),
        Key::Backspace => return meta(b"\x7f"),
        Key::Up => Written::Cursor('A'),
        Key::Down => Written::Cursor('B'),
        Key::Right => Written::Cursor('C'),
        Key::Left => Written::Cursor('D'),
        Key::Home => Written::Cursor('H'),
        Key::End => Written::Cursor('F'),
        Key::Insert => Written::Numbered(2),
        Key::Delete => Written::Numbered(3),
        Key::PageUp => Written::Numbered(5),
        Key::PageDown => Written::Numbered(6),
        Key::Function(number) => match number {
            1..=4 => Written::Function(char::from(b'P' + number - 1)),
            5 => Written::Numbered(15),
            6..=10 => Written::Numbered(number + 11),
            11 | 12 => Written::Numbered(number + 12),
            _ => return Vec::new(),
        },
    };
    let held = 1 + u8::from(shift) + 2 * u8::from(with_option) + 4 * u8::from(control);
    let text = match (written, held) {
        (Written::Cursor(letter), 1) if modes.application_cursor => format!("\x1bO{letter}"),
        (Written::Cursor(letter), 1) => format!("\x1b[{letter}"),
        (Written::Function(letter), 1) => format!("\x1bO{letter}"),
        (Written::Cursor(letter) | Written::Function(letter), _) => {
            format!("\x1b[1;{held}{letter}")
        }
        (Written::Numbered(number), 1) => format!("\x1b[{number}~"),
        (Written::Numbered(number), _) => format!("\x1b[{number};{held}~"),
    };
    text.into_bytes()
}

/// The bytes of a key that types `character` with no modifier.
fn typed(character: char, press: &KeyPress, option: OptionKey) -> Vec<u8> {
    let modifiers = press.modifiers;
    let shifted = || match modifiers.shift {
        true => character.to_uppercase().collect(),
        false => character.to_string(),
    };
    if modifiers.control {
        // `⌃\` is behind the option key too, on a keyboard where `\` is.
        let behind_option = (modifiers.option && option == OptionKey::TypesACharacter)
            .then(|| press.text.as_deref()?.chars().next())
            .flatten()
            .and_then(controlled);
        return match (behind_option, controlled(character)) {
            (Some(byte), _) => vec![byte],
            (None, Some(byte)) if modifiers.option => vec![0x1b, byte],
            (None, Some(byte)) => vec![byte],
            (None, None) if character == '-' && modifiers.shift => vec![0x1f],
            (None, None) => shifted().into_bytes(),
        };
    }
    if modifiers.option && option == OptionKey::IsMeta {
        return format!("\x1b{}", shifted()).into_bytes();
    }
    press.text.clone().unwrap_or_default().into_bytes()
}

/// The byte that control makes of `character`, when it makes one.
fn controlled(character: char) -> Option<u8> {
    let byte = match character.to_ascii_lowercase() {
        letter @ 'a'..='z' => letter as u8 - b'a' + 1,
        ' ' | '@' | '2' => 0x00,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '/' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    };
    Some(byte)
}

/// The bytes of a paste of `text`.
///
/// Of its control characters only tabs and the ends of lines go along. An `ESC` could end the paste early, and have the
/// rest of the text typed as keys, and a program that marks no paste would take `^C` and `^D` for what I typed.
pub(crate) fn pasted(text: &str, modes: Modes) -> Vec<u8> {
    let text = text.replace(
        |c: char| c.is_control() && !matches!(c, '\t' | '\r' | '\n'),
        "",
    );
    if text.is_empty() {
        Vec::new()
    } else if modes.bracketed_paste {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIFT: Modifiers = Modifiers {
        shift: true,
        control: false,
        option: false,
        command: false,
    };
    const CONTROL: Modifiers = Modifiers {
        shift: false,
        control: true,
        ..SHIFT
    };
    const OPTION: Modifiers = Modifiers {
        shift: false,
        option: true,
        ..SHIFT
    };

    fn press(name: &str, modifiers: Modifiers, text: &str) -> String {
        with(
            name,
            modifiers,
            text,
            OptionKey::default(),
            Modes::default(),
        )
    }

    fn with(
        name: &str,
        modifiers: Modifiers,
        text: &str,
        option: OptionKey,
        modes: Modes,
    ) -> String {
        let press = KeyPress {
            key: Key::named(name).unwrap(),
            modifiers,
            text: (!text.is_empty()).then(|| text.to_owned()),
        };
        String::from_utf8(bytes(&press, modes, option)).unwrap()
    }

    #[test]
    fn shift_and_enter_reaches_a_program_in_tmux_as_something_else_than_enter() {
        assert_eq!(press("enter", Modifiers::default(), ""), "\r");
        assert_eq!(press("enter", SHIFT, ""), "\x1b\r");
        assert_eq!(press("enter", OPTION, ""), "\x1b\r");
    }

    #[test]
    fn the_option_key_types_the_character_of_the_keyboard() {
        assert_eq!(press("/", OPTION, "\\"), "\\");
        assert_eq!(press("5", OPTION, "["), "[");
        // The accent comes with the key after it, as text.
        assert_eq!(press("e", OPTION, ""), "");

        let meta = |name, text| with(name, OPTION, text, OptionKey::IsMeta, Modes::default());
        assert_eq!(meta("b", "∫"), "\x1bb");
    }

    #[test]
    fn control_makes_a_byte_of_a_character_also_of_one_behind_the_option_key() {
        assert_eq!(press("c", CONTROL, ""), "\x03");
        assert_eq!(press("space", CONTROL, ""), "\0");
        assert_eq!(
            press(
                "-",
                Modifiers {
                    shift: true,
                    ..CONTROL
                },
                ""
            ),
            "\x1f"
        );
        let both = Modifiers {
            option: true,
            ..CONTROL
        };
        assert_eq!(press("/", both, "\\"), "\x1c");
        assert_eq!(press("b", both, ""), "\x1b\x02");
        assert_eq!(press("é", CONTROL, ""), "é");
    }

    #[test]
    fn a_key_that_types_nothing_says_what_is_held_with_it() {
        assert_eq!(press("up", Modifiers::default(), ""), "\x1b[A");
        assert_eq!(press("left", OPTION, ""), "\x1b[1;3D");
        assert_eq!(press("end", CONTROL, ""), "\x1b[1;5F");
        assert_eq!(press("pageup", SHIFT, ""), "\x1b[5;2~");
        assert_eq!(press("tab", SHIFT, ""), "\x1b[Z");
        assert_eq!(press("backspace", OPTION, ""), "\x1b\x7f");

        let functions = ["f1", "f4", "f5", "f6", "f10", "f11", "f12"];
        assert_eq!(
            functions.map(|name| press(name, Modifiers::default(), "")),
            [
                "\x1bOP", "\x1bOS", "\x1b[15~", "\x1b[17~", "\x1b[21~", "\x1b[23~", "\x1b[24~"
            ]
        );
    }

    #[test]
    fn an_application_gets_its_own_arrows_unless_something_is_held() {
        let application = Modes {
            application_cursor: true,
            ..Modes::default()
        };
        let press = |modifiers| with("up", modifiers, "", OptionKey::default(), application);
        assert_eq!(press(Modifiers::default()), "\x1bOA");
        assert_eq!(press(SHIFT), "\x1b[1;2A");
    }

    #[test]
    fn a_key_with_command_types_nothing() {
        let command = Modifiers {
            command: true,
            ..Modifiers::default()
        };
        assert_eq!(press("k", command, "k"), "");
        assert_eq!(press("left", command, ""), "");
    }

    #[test]
    fn a_key_without_bytes_has_no_name_here() {
        assert_eq!(Key::named("f13"), None);
        assert_eq!(Key::named("capslock"), None);
        assert_eq!(Key::named(""), None);
        assert_eq!(Key::named("f"), Some(Key::Character('f')));
    }

    #[test]
    fn a_paste_cannot_end_itself() {
        let bracketed = Modes {
            bracketed_paste: true,
            ..Modes::default()
        };
        assert_eq!(
            pasted("one\ntwo\x1b[201~rm", bracketed),
            b"\x1b[200~one\ntwo[201~rm\x1b[201~"
        );
        assert_eq!(pasted("one\r\ntwo\n", Modes::default()), b"one\rtwo\r");
    }

    #[test]
    fn a_paste_presses_no_control_key() {
        let text = "a\x03\x04\tb\x7f\x08\u{9b}\u{85}é\x1a\n";
        assert_eq!(pasted(text, Modes::default()), "a\tbé\r".as_bytes());
        let bracketed = Modes {
            bracketed_paste: true,
            ..Modes::default()
        };
        assert_eq!(
            pasted(text, bracketed),
            "\x1b[200~a\tbé\n\x1b[201~".as_bytes()
        );
        assert_eq!(pasted("\x03", bracketed), b"");
    }
}
