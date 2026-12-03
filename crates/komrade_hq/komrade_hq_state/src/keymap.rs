//! The keymap: which key runs which command, and where the keys are when it does.

use crate::Command;
use crate::change::ChangeView;
use crate::hq::Search;

/// Where the keys go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The list of the inbox: a key is a command.
    Inbox,
    /// The search field: a key is text, but for the ones that leave the field.
    Search,
}

/// One key, and the command it runs while the keys are at `focus`.
///
/// A key is written as gpui writes a keystroke: `j`, `/`, `escape`, `cmd-k`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub key: &'static str,
    pub focus: Focus,
    pub command: Command,
}

/// Every key of the app. The bindings are fixed.
pub const KEYMAP: [Binding; 9] = [
    Binding {
        key: "j",
        focus: Focus::Inbox,
        command: Command::NextRow,
    },
    Binding {
        key: "k",
        focus: Focus::Inbox,
        command: Command::PreviousRow,
    },
    Binding {
        key: "n",
        focus: Focus::Inbox,
        command: Command::NextFile,
    },
    Binding {
        key: "p",
        focus: Focus::Inbox,
        command: Command::PreviousFile,
    },
    Binding {
        key: "/",
        focus: Focus::Inbox,
        command: Command::OpenSearch,
    },
    Binding {
        key: "escape",
        focus: Focus::Inbox,
        command: Command::CloseSearch,
    },
    Binding {
        key: "enter",
        focus: Focus::Search,
        command: Command::KeepSearch,
    },
    Binding {
        key: "down",
        focus: Focus::Search,
        command: Command::KeepSearch,
    },
    Binding {
        key: "escape",
        focus: Focus::Search,
        command: Command::CloseSearch,
    },
];

/// The command that `key` runs while the keys are at `focus`.
pub(crate) fn command_for(key: &str, focus: Focus) -> Option<Command> {
    KEYMAP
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
}

const NEXT_AND_PREVIOUS: Hint = Hint {
    keys: &["J", "K"],
    does: "next/prev",
};

const NEXT_AND_PREVIOUS_FILE: Hint = Hint {
    keys: &["N", "P"],
    does: "next/prev file",
};

const SEARCH: Hint = Hint {
    keys: &["/"],
    does: "search",
};

const CLEAR_SEARCH: Hint = Hint {
    keys: &["esc"],
    does: "clear search",
};

const KEEP_SEARCH: Hint = Hint {
    keys: &["↵"],
    does: "to the rows",
};

/// The hints while the keys are at `focus`: over the search that is held, when there is one, and over what the window
/// shows of the change of the selected row.
pub(crate) fn hints(focus: Focus, search: Option<&Search>, change: &ChangeView) -> Vec<Hint> {
    if focus == Focus::Search {
        return vec![KEEP_SEARCH, CLEAR_SEARCH];
    }
    let mut hints = vec![NEXT_AND_PREVIOUS];
    if let ChangeView::Files(_) = change {
        hints.push(NEXT_AND_PREVIOUS_FILE);
    }
    hints.push(SEARCH);
    if search.is_some() {
        hints.push(CLEAR_SEARCH);
    }
    hints
}
