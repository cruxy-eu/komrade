//! What I type: a key as the state takes it, and the text that macOS makes of several.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::{App, Bounds, InputHandler, Keystroke, Pixels, Point, UTF16Selection, Window};
use komrade_kernel::SessionId;

use super::{Run, TypedNow};
use crate::keys::{Key, KeyPress, Modifiers, OptionKey};
use crate::state::TerminalInput;

/// `keystroke` as a key of the session, or none for one that is the app's, that no terminal has bytes for, or that macOS
/// makes the text of. `typed_now` is asked where gpui says no text: with `⌃`.
pub(super) fn pressed(
    keystroke: &Keystroke,
    option_key: OptionKey,
    typed_now: TypedNow,
) -> Option<KeyPress> {
    let modifiers = modifiers(keystroke.modifiers);
    if modifiers.command {
        return None;
    }
    let key = Key::named(&keystroke.key)?;
    let is_meta = modifiers.option && option_key == OptionKey::IsMeta;
    if matches!(key, Key::Character(_)) && !modifiers.control && !is_meta {
        return None;
    }
    let is_behind_option = modifiers.control && modifiers.option && !is_meta;
    let text = match &keystroke.key_char {
        None if is_behind_option => typed_now(),
        text => text.clone(),
    };
    Some(KeyPress {
        key,
        modifiers,
        text,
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

    /// The text is `text` now, and the session does not have it yet.
    fn mark(&mut self, text: &str) {
        self.text = text.to_owned();
    }

    /// Ends it, and returns the text as it stands: the session gets it when that is what macOS wants.
    pub fn end(&mut self) -> Option<String> {
        Some(std::mem::take(&mut self.text)).filter(|text| !text.is_empty())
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

impl Typing {
    fn typed(&self, text: String, window: &mut Window, cx: &mut App) {
        (self.run)(TerminalInput::Typed { text }, window, cx);
    }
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
        self.composing.borrow_mut().end();
        if !text.is_empty() {
            self.typed(text.to_owned(), window, cx);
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
        self.composing.borrow_mut().mark(text);
        window.refresh();
    }

    /// macOS takes the text as it stands.
    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        let accepted = self.composing.borrow_mut().end();
        if let Some(text) = accepted {
            self.typed(text, window, cx);
        }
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
    /// What it repeats is made by gpui, which leaves caps lock out: `A`, and then `aaa`.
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
    use crate::keys;
    use crate::modes::Modes;

    fn press(written: &'static str) -> Option<KeyPress> {
        with(written, OptionKey::TypesACharacter)
    }

    fn with(written: &'static str, option_key: OptionKey) -> Option<KeyPress> {
        let keystroke = Keystroke::parse(written).expect("it is a keystroke");
        pressed(&keystroke, option_key, || None)
    }

    #[test]
    fn control_with_a_character_behind_option_has_that_character() {
        // `[` on a German keyboard, and on a French one, where I hold shift too and gpui says the digit alone.
        let keystroke = Keystroke::parse("ctrl-alt-5").expect("it is a keystroke");
        let on = |option_key| {
            let press = pressed(&keystroke, option_key, || Some("[".to_owned()));
            keys::bytes(
                &press.expect("it is a key of the session"),
                Modes::default(),
                option_key,
            )
        };
        assert_eq!(on(OptionKey::TypesACharacter), b"\x1b");
        assert_eq!(on(OptionKey::IsMeta), b"\x1b\x1d");
    }

    #[test]
    fn a_composition_is_shown_until_it_ends_or_i_go_elsewhere() {
        let mut composing = Composing::default();
        composing.is_in(&SessionId::from("one"));
        assert_eq!(composing.end(), None);

        composing.mark("´");
        composing.is_in(&SessionId::from("one"));
        assert_eq!(composing.text(), Some("´"));
        composing.mark("にほ");
        assert_eq!(composing.length(), 2);
        assert_eq!(composing.end().as_deref(), Some("にほ"));
        assert_eq!(composing.text(), None);

        composing.mark("´");
        composing.is_in(&SessionId::from("two"));
        assert_eq!(composing.end(), None);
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
