//! The keys of a change: which key runs which of its commands, and the hints that name them.

use komrade_hq_shell::{Binding, Focus, Hint, HintKind};

use crate::options::{DiffScope, FileTree};
use crate::state::ChangeCommand;
use crate::view::{ChangeView, Fold};

/// Every key of a change. The bindings are fixed.
pub const KEYMAP: [Binding<ChangeCommand>; 5] = [
    Binding {
        key: "n",
        focus: Focus::Commands,
        command: ChangeCommand::NextFile,
    },
    Binding {
        key: "p",
        focus: Focus::Commands,
        command: ChangeCommand::PreviousFile,
    },
    Binding {
        key: "x",
        focus: Focus::Commands,
        command: ChangeCommand::ToggleFold,
    },
    Binding {
        key: "alt-f",
        focus: Focus::Commands,
        command: ChangeCommand::ToggleFileTree,
    },
    Binding {
        key: "alt-a",
        focus: Focus::Commands,
        command: ChangeCommand::ToggleScope,
    },
];

const NEXT_AND_PREVIOUS_FILE: Hint = Hint {
    keys: &["N", "P"],
    does: "next/prev file",
    kind: HintKind::Moves,
};

const EXPAND: Hint = Hint {
    keys: &["X"],
    does: "expand",
    kind: HintKind::Acts,
};

const COLLAPSE: Hint = Hint {
    keys: &["X"],
    does: "collapse",
    kind: HintKind::Acts,
};

const HIDE_TREE: Hint = Hint {
    keys: &["⌥F"],
    does: "hide tree",
    kind: HintKind::Acts,
};

const SHOW_TREE: Hint = Hint {
    keys: &["⌥F"],
    does: "show tree",
    kind: HintKind::Acts,
};

const ALL_FILES: Hint = Hint {
    keys: &["⌥A"],
    does: "all files",
    kind: HintKind::Acts,
};

const ONE_FILE: Hint = Hint {
    keys: &["⌥A"],
    does: "one file",
    kind: HintKind::Acts,
};

/// The hints of a change while the keys are at `focus`, over what the window shows of it.
pub(crate) fn hints(focus: Focus, view: &ChangeView) -> Vec<Hint> {
    let (Focus::Commands, ChangeView::Files(files)) = (focus, view) else {
        return Vec::new();
    };
    let fold = files.code.head().map(|head| match head.fold {
        Fold::Collapsed => EXPAND,
        Fold::Expanded => COLLAPSE,
    });
    let tree = match files.options.file_tree {
        FileTree::Shown => HIDE_TREE,
        FileTree::Hidden => SHOW_TREE,
    };
    let scope = match files.options.scope {
        DiffScope::OneFile => ALL_FILES,
        DiffScope::AllFiles => ONE_FILE,
    };
    [NEXT_AND_PREVIOUS_FILE]
        .into_iter()
        .chain(fold)
        .chain([tree, scope])
        .collect()
}
