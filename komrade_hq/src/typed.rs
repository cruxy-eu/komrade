//! The names of a key on a keyboard that has the characters elsewhere than mine.
//!
//! The commands name their keys as an American keyboard has them, and gpui names a key by what stands on it: `\` is
//! `alt-/` on a French keyboard, and `⌘[` is `alt-cmd-5` on a German one. So a key that runs nothing under that name is
//! looked up by the character that it types, and with ⌘ by the digit that is at its place.

/// What is held down with a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// ⌃ or fn, among others: such a key types nothing.
    Control,
    /// ⌘ alone.
    Command,
    /// ⌘ with ⇧, ⌥ or both.
    CommandAndMore,
    /// ⇧, ⌥, both or nothing.
    NoCommand,
}

/// What a key is besides the name that gpui has for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TypedKey {
    /// What it types with the ⇧ and the ⌥ that are held, as if ⌘ were not.
    pub character: Option<String>,
    /// The digit that an American keyboard has at its place in the row of digits.
    pub digit: Option<char>,
}

impl TypedKey {
    /// The names to look the key up by when gpui's own runs nothing, in this order.
    ///
    /// A letter with ⌘ has none by its character: some layouts are another one while ⌘ is held, and gpui names the key
    /// by that one.
    pub fn names(&self, held: Held) -> Vec<String> {
        let with_command = match held {
            Held::Control => return Vec::new(),
            Held::Command | Held::CommandAndMore => "cmd-",
            Held::NoCommand => "",
        };
        let mut characters = self.character.as_deref().unwrap_or_default().chars();
        let character = match (characters.next(), characters.next()) {
            (Some(one), None) if !(one.is_alphabetic() || one.is_control() || one == ' ') => {
                Some(one)
            }
            _ => None,
        };
        let digit = self.digit.filter(|_| held == Held::Command);
        let names = character.into_iter().chain(digit);
        names.map(|name| format!("{with_command}{name}")).collect()
    }
}

/// The digit that an American keyboard has at the place that macOS gives the number `code`, in the row above the
/// letters.
pub fn digit_at(code: u16) -> Option<char> {
    match code {
        18 => Some('1'),
        19 => Some('2'),
        20 => Some('3'),
        21 => Some('4'),
        23 => Some('5'),
        22 => Some('6'),
        26 => Some('7'),
        28 => Some('8'),
        25 => Some('9'),
        29 => Some('0'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(held: Held, character: &str, digit: Option<char>) -> Vec<String> {
        let character = Some(character.to_owned());
        TypedKey { character, digit }.names(held)
    }

    #[test]
    fn a_character_behind_option_is_the_key_it_is_on_an_american_keyboard() {
        // French ⇧⌥: and German ⇧⌥7.
        assert_eq!(names(Held::NoCommand, "\\", None), ["\\"]);
        // German ⌥⌘5, and ⇧⌥⌘5 on a French one.
        assert_eq!(names(Held::CommandAndMore, "[", Some('5')), ["cmd-["]);
    }

    #[test]
    fn a_digit_with_command_is_the_key_at_its_place() {
        // French ⌘& and ⌘à.
        assert_eq!(names(Held::Command, "&", Some('1')), ["cmd-&", "cmd-1"]);
        assert_eq!(names(Held::Command, "à", digit_at(29)), ["cmd-0"]);
        // American ⇧⌘1 is not ⌘1.
        assert_eq!(names(Held::CommandAndMore, "!", Some('1')), ["cmd-!"]);
    }

    #[test]
    fn a_letter_with_command_and_a_key_with_control_have_no_other_name() {
        for held in [Held::Command, Held::CommandAndMore, Held::Control] {
            assert_eq!(names(held, "k", None), Vec::<String>::new());
        }
        assert_eq!(names(Held::Control, "[", Some('5')), Vec::<String>::new());
        assert_eq!(names(Held::NoCommand, "\t", None), Vec::<String>::new());
        assert_eq!(names(Held::NoCommand, "", None), Vec::<String>::new());
    }
}
