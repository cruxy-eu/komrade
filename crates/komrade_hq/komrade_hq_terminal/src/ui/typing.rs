//! What I type: a key as the state takes it, and the text that macOS makes of several.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::{App, Bounds, InputHandler, Keystroke, Pixels, Point, UTF16Selection, Window};
use komrade_kernel::SessionId;

use super::Run;
use crate::keys::{Key, KeyPress, Modifiers, OptionKey};
use crate::state::TerminalInput;

/// `keystroke` as a key of the session, or none for one that is the app's, that no terminal has bytes for, or that macOS
/// makes the text of.
pub(super) fn pressed(keystroke: &Keystroke, option_key: OptionKey) -> Option<KeyPress> {
    let modifiers = modifiers(keystroke.modifiers);
    if modifiers.command {
        return None;
    }
    let key = Key::named(&keystroke.key)?;
    let is_meta = modifiers.option && option_key == OptionKey::IsMeta;
    if matches!(key, Key::Character(_)) && !modifiers.control && !is_meta {
        return None;
    }
    Some(KeyPress {
        key,
        modifiers,
        text: keystroke.key_char.clone(),
    })
}

pub(super) fn modifiers(held: gpui::Modifiers) -> Modifiers {
    Modifiers {
        shift: held.shift,
        control: held.control,
        option: held.alt,
        command: held.platform,
    }
}

/// The text that I am making with an accent or an input method, and that the session does not have yet.
#[derive(Debug, Default)]
pub(super) struct Composing {
    session: Option<SessionId>,
    text: String,
}

impl Composing {
    /// It ends when I go to another session.
    pub fn is_in(&mut self, session: &SessionId) {
        if self.session.as_ref() != Some(session) {
            self.session = Some(session.clone());
            self.text.clear();
        }
    }

    pub fn text(&self) -> Option<&str> {
        (!self.text.is_empty()).then_some(self.text.as_str())
    }

    fn length(&self) -> usize {
        self.text.encode_utf16().count()
    }
}

/// What macOS hands the text of my keys to.
pub(super) struct Typing {
    pub composing: Rc<RefCell<Composing>>,
    /// The cell that the cursor is on, where an input method shows what it can make.
    pub cursor: Rc<Cell<Bounds<Pixels>>>,
    pub run: Run,
}

impl InputHandler for Typing {
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut App,
    ) -> Option<UTF16Selection> {
        let end = self.composing.borrow().length();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
        let length = self.composing.borrow().length();
        (length > 0).then_some(0..length)
    }

    /// What is on the screen is the program's, and no text to change.
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<String> {
        None
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.composing.borrow_mut().text.clear();
        if !text.is_empty() {
            let text = text.to_owned();
            (self.run)(TerminalInput::Typed { text }, window, cx);
        }
        window.refresh();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        window: &mut Window,
        _: &mut App,
    ) {
        self.composing.borrow_mut().text = text.to_owned();
        window.refresh();
    }

    fn unmark_text(&mut self, window: &mut Window, _: &mut App) {
        self.composing.borrow_mut().text.clear();
        window.refresh();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<Bounds<Pixels>> {
        Some(self.cursor.get())
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<usize> {
        None
    }

    /// A key that I hold goes on, and offers no accents: a program in a terminal moves by it.
    fn apple_press_and_hold_enabled(&mut self) -> bool {
        false
    }

    fn prefers_ime_for_printable_keys(&mut self, _: &mut Window, _: &mut App) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(written: &'static str) -> Option<KeyPress> {
        with(written, OptionKey::TypesACharacter)
    }

    fn with(written: &'static str, option_key: OptionKey) -> Option<KeyPress> {
        let keystroke = Keystroke::parse(written).expect("it is a keystroke");
        pressed(&keystroke, option_key)
    }

    #[test]
    fn a_key_with_option_is_taken_at_once_when_that_is_meta() {
        assert_eq!(press("alt-b"), None);
        let meta = with("alt-b", OptionKey::IsMeta);
        assert_eq!(meta.map(|it| it.key), Some(Key::Character('b')));
    }

    #[test]
    fn a_key_that_types_waits_for_its_text_and_any_other_one_does_not() {
        for typed in ["a", "shift-a", "alt-5", "space", "é"] {
            assert_eq!(press(typed), None, "{typed}");
        }
        for (written, key) in [
            ("enter", Key::Enter),
            ("shift-enter", Key::Enter),
            ("tab", Key::Tab),
            ("escape", Key::Escape),
            ("alt-left", Key::Left),
            ("ctrl-c", Key::Character('c')),
            ("ctrl-space", Key::Character(' ')),
            ("f5", Key::Function(5)),
        ] {
            assert_eq!(press(written).map(|it| it.key), Some(key), "{written}");
        }
    }

    #[test]
    fn a_key_with_command_is_the_apps() {
        assert_eq!(press("cmd-c"), None);
        assert_eq!(press("cmd-left"), None);
        assert_eq!(press("ctrl-cmd-f"), None);
    }
}
