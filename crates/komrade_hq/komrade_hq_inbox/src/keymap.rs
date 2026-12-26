//! The keys of the inbox: which key runs which of its commands, and the hints that name them.

use komrade_hq_shell::{Binding, Focus, Hint, HintKind, command_for};

use crate::state::InboxCommand;
use crate::view::InboxView;

/// Every key of the inbox. The bindings are fixed.
///
/// The one text field of the app is the search of the inbox, so the keys that leave a field are its own, and the one menu
/// that is searched is the one of the worktrees that are not adopted.
pub const KEYMAP: [Binding<InboxCommand>; 20] = [
    Binding {
        key: "j",
        focus: Focus::Commands,
        command: InboxCommand::NextRow,
    },
    Binding {
        key: "k",
        focus: Focus::Commands,
        command: InboxCommand::PreviousRow,
    },
    Binding {
        key: "down",
        focus: Focus::Commands,
        command: InboxCommand::NextRow,
    },
    Binding {
        key: "up",
        focus: Focus::Commands,
        command: InboxCommand::PreviousRow,
    },
    Binding {
        key: "left",
        focus: Focus::Commands,
        command: InboxCommand::CollapseOrLeave,
    },
    Binding {
        key: "right",
        focus: Focus::Commands,
        command: InboxCommand::Expand,
    },
    Binding {
        key: "space",
        focus: Focus::Commands,
        command: InboxCommand::ToggleSelectedHeading,
    },
    Binding {
        key: "e",
        focus: Focus::Commands,
        command: InboxCommand::NextRepository,
    },
    Binding {
        key: "/",
        focus: Focus::Commands,
        command: InboxCommand::OpenSearch,
    },
    Binding {
        key: "enter",
        focus: Focus::Commands,
        command: InboxCommand::OpenSelected,
    },
    Binding {
        key: "escape",
        focus: Focus::Commands,
        command: InboxCommand::CloseSearch,
    },
    Binding {
        key: "t",
        focus: Focus::Commands,
        command: InboxCommand::OpenSession,
    },
    Binding {
        key: "enter",
        focus: Focus::Text,
        command: InboxCommand::KeepSearch,
    },
    Binding {
        key: "down",
        focus: Focus::Text,
        command: InboxCommand::KeepSearch,
    },
    Binding {
        key: "escape",
        focus: Focus::Text,
        command: InboxCommand::CloseSearch,
    },
    Binding {
        key: "u",
        focus: Focus::Commands,
        command: InboxCommand::OpenNotAdoptedHere,
    },
    Binding {
        key: "down",
        focus: Focus::Menu,
        command: InboxCommand::NextNotAdopted,
    },
    Binding {
        key: "up",
        focus: Focus::Menu,
        command: InboxCommand::PreviousNotAdopted,
    },
    Binding {
        key: "enter",
        focus: Focus::Menu,
        command: InboxCommand::ChooseNotAdopted,
    },
    Binding {
        key: "escape",
        focus: Focus::Menu,
        command: InboxCommand::CloseNotAdopted,
    },
];

const NEXT_AND_PREVIOUS: Hint = Hint {
    keys: &["J", "K"],
    does: "next/prev workspace",
    kind: HintKind::Moves,
};

const NEXT_REPOSITORY: Hint = Hint {
    keys: &["E"],
    does: "repository",
    kind: HintKind::Moves,
};

const SEARCH: Hint = Hint {
    keys: &["/"],
    does: "search",
    kind: HintKind::Acts,
};

const CLEAR_SEARCH: Hint = Hint {
    keys: &["esc"],
    does: "clear search",
    kind: HintKind::Acts,
};

const KEEP_SEARCH: Hint = Hint {
    keys: &["↵"],
    does: "to the rows",
    kind: HintKind::Acts,
};

const OPEN_SESSION: Hint = Hint {
    keys: &["T"],
    does: "open session",
    kind: HintKind::Acts,
};

const IN_THE_MENU: [Hint; 3] = [
    Hint {
        keys: &["↑", "↓"],
        does: "next/prev worktree",
        kind: HintKind::Moves,
    },
    Hint {
        keys: &["↵"],
        does: "choose",
        kind: HintKind::Acts,
    },
    Hint {
        keys: &["esc"],
        does: "close",
        kind: HintKind::Acts,
    },
];

/// Whether the inbox holds a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Searching {
    Held,
    NotHeld,
}

/// Whether the selected row has a session to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Session {
    Selected,
    None,
}

/// How many repositories the selected tile has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Repositories {
    One,
    Several,
}

/// The command that `key` runs in the inbox as `view` shows it, while the keys are at `focus`. Escape closes one thing at
/// a time: the menu of Display options, then the search. With neither it runs none, so something else may want it.
pub(crate) fn command_in(view: &InboxView, key: &str, focus: Focus) -> Option<InboxCommand> {
    match command_for(&KEYMAP, key, focus)? {
        InboxCommand::CloseSearch if view.display.open => Some(InboxCommand::ToggleDisplayOptions),
        InboxCommand::CloseSearch if view.search.is_none() => None,
        command => Some(command),
    }
}

/// The hints of the inbox while the keys are at `focus`.
pub(crate) fn hints(
    focus: Focus,
    searching: Searching,
    session: Session,
    repositories: Repositories,
) -> Vec<Hint> {
    let mut hints = match (focus, searching) {
        (Focus::Menu, _) => return IN_THE_MENU.to_vec(),
        (Focus::Text, _) => return vec![KEEP_SEARCH, CLEAR_SEARCH],
        (Focus::Commands, Searching::Held) => vec![NEXT_AND_PREVIOUS, SEARCH, CLEAR_SEARCH],
        (Focus::Commands, Searching::NotHeld) => vec![NEXT_AND_PREVIOUS, SEARCH],
    };
    if repositories == Repositories::Several {
        hints.push(NEXT_REPOSITORY);
    }
    if session == Session::Selected {
        hints.push(OPEN_SESSION);
    }
    hints
}
