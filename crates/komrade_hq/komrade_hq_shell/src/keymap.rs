//! The words of a keymap: where the keys are, which key runs which command there, and the hints that name them.
//!
//! A feature holds its own keymap, over its own commands. The app joins them, and asks each in turn.

/// Where the keys go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The window: a key is a command.
    Commands,
    /// A text field: a key is text, but for the ones that leave the field.
    Text,
    /// The search field of a menu that is open: a key is text, but for the ones that move through the menu, choose and
    /// close it.
    Menu,
}

/// One key, and the command it runs while the keys are at `focus`.
///
/// A key is written as gpui writes a keystroke: `j`, `/`, `escape`, `cmd-k`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding<C> {
    pub key: &'static str,
    pub focus: Focus,
    pub command: C,
}

/// The command that `key` runs in `keymap` while the keys are at `focus`.
pub fn command_for<C: Clone>(keymap: &[Binding<C>], key: &str, focus: Focus) -> Option<C> {
    keymap
        .iter()
        .find(|binding| binding.key == key && binding.focus == focus)
        .map(|binding| binding.command.clone())
}

/// Keys that work right now, as the bar at the foot of the window names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hint {
    /// The keys, as their caps read.
    pub keys: &'static [&'static str],
    pub does: &'static str,
    pub kind: HintKind,
}

/// What the keys of a hint are for. The bar names the keys that move before the keys that act.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HintKind {
    /// They move through something: the rows, the files.
    Moves,
    /// They do something where I am.
    Acts,
}

/// The hints of every feature as the bar names them: the keys that move first, and then the keys that act, each
/// kind in the order it was handed in.
pub fn in_order(mut hints: Vec<Hint>) -> Vec<Hint> {
    hints.sort_by_key(|hint| hint.kind);
    hints
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: Hint = Hint {
        keys: &["J"],
        does: "down",
        kind: HintKind::Moves,
    };
    const FIND: Hint = Hint {
        keys: &["/"],
        does: "find",
        kind: HintKind::Acts,
    };
    const ACROSS: Hint = Hint {
        keys: &["N"],
        does: "across",
        kind: HintKind::Moves,
    };
    const OPEN: Hint = Hint {
        keys: &["X"],
        does: "open",
        kind: HintKind::Acts,
    };

    #[test]
    fn a_key_runs_its_command_where_it_is_bound_and_nothing_elsewhere() {
        let keymap = [
            Binding {
                key: "j",
                focus: Focus::Commands,
                command: "down",
            },
            Binding {
                key: "escape",
                focus: Focus::Text,
                command: "leave",
            },
        ];

        assert_eq!(command_for(&keymap, "j", Focus::Commands), Some("down"));
        assert_eq!(command_for(&keymap, "j", Focus::Text), None);
        assert_eq!(command_for(&keymap, "escape", Focus::Text), Some("leave"));
        assert_eq!(command_for(&keymap, "q", Focus::Commands), None);
    }

    #[test]
    fn the_keys_that_move_are_named_before_the_keys_that_act_and_each_kind_keeps_its_order() {
        assert_eq!(
            in_order(vec![DOWN, FIND, ACROSS, OPEN]),
            [DOWN, ACROSS, FIND, OPEN]
        );
    }
}
