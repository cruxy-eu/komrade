//! Where the keys are, and the keys that work in a field alone.
//!
//! What a key does anywhere else is a [named command](crate::Named), which the palette and the list of every key show
//! too.

/// Where the keys go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The list, where they start: a key is a command.
    Commands,
    /// The main area, on Changes, with no tab, or on a place: a key is a command too.
    Tab,
    /// The main area, on a session: every key without `⌘` is typed into it.
    Session,
    /// The text field of the list: a key is text, but for the ones that leave the field.
    Text,
    /// A text field of a place, as in [`Text`](Self::Text).
    TextInPlace,
    /// What is open over the window, the palette, a dialog or the list of every key: it has them until it closes.
    Menu,
}

/// One key of a field, and the command it runs while the keys are at `focus`.
///
/// A key is written as gpui writes a keystroke: `j`, `/`, `escape`, `cmd-k`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding<C> {
    pub key: &'static str,
    pub focus: Focus,
    pub command: C,
}

/// The command that `key` runs in `bindings` while the keys are at `focus`.
pub fn bound_to<C: Clone>(bindings: &[Binding<C>], key: &str, focus: Focus) -> Option<C> {
    bindings
        .iter()
        .find(|binding| binding.key == key && binding.focus == focus)
        .map(|binding| binding.command.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_runs_its_command_where_it_is_bound_and_nothing_elsewhere() {
        let bindings = [Binding {
            key: "escape",
            focus: Focus::Text,
            command: "leave",
        }];

        assert_eq!(bound_to(&bindings, "escape", Focus::Text), Some("leave"));
        assert_eq!(bound_to(&bindings, "escape", Focus::Commands), None);
        assert_eq!(bound_to(&bindings, "q", Focus::Text), None);
    }
}
