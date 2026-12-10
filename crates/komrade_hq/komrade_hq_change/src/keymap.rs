//! The keys of a change: which key runs which of its commands, and the hints that name them.

use komrade_hq_shell::{Binding, Focus, Hint, HintKind};

use crate::options::{DiffScope, FileTree};
use crate::state::ChangeCommand;
use crate::tree::TreeRow;
use crate::view::{ChangeView, Fold};

/// Every key of a change. The bindings are fixed.
pub const KEYMAP: [Binding<ChangeCommand>; 13] = [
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
        key: "shift-x",
        focus: Focus::Commands,
        command: ChangeCommand::ToggleFolderOfFile,
    },
    Binding {
        key: "cmd-1",
        focus: Focus::Commands,
        command: ChangeCommand::ToggleFileTree,
    },
    Binding {
        key: "alt-a",
        focus: Focus::Commands,
        command: ChangeCommand::ToggleScope,
    },
    // ⌘+ is ⌘= on a keyboard that has + over =, and reaches the app as either, with or without its shift.
    Binding {
        key: "cmd-=",
        focus: Focus::Commands,
        command: ChangeCommand::ZoomIn,
    },
    Binding {
        key: "cmd-shift-=",
        focus: Focus::Commands,
        command: ChangeCommand::ZoomIn,
    },
    Binding {
        key: "cmd-+",
        focus: Focus::Commands,
        command: ChangeCommand::ZoomIn,
    },
    Binding {
        key: "cmd--",
        focus: Focus::Commands,
        command: ChangeCommand::ZoomOut,
    },
    Binding {
        key: "cmd-0",
        focus: Focus::Commands,
        command: ChangeCommand::ZoomReset,
    },
    Binding {
        key: "cmd-c",
        focus: Focus::Commands,
        command: ChangeCommand::Copy,
    },
    Binding {
        key: "cmd-a",
        focus: Focus::Commands,
        command: ChangeCommand::SelectAll,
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

const COLLAPSE_FOLDER: Hint = Hint {
    keys: &["⇧X"],
    does: "collapse folder",
    kind: HintKind::Acts,
};

const EXPAND_FOLDER: Hint = Hint {
    keys: &["⇧X"],
    does: "expand folder",
    kind: HintKind::Acts,
};

const HIDE_TREE: Hint = Hint {
    keys: &["⌘1"],
    does: "hide tree",
    kind: HintKind::Acts,
};

const SHOW_TREE: Hint = Hint {
    keys: &["⌘1"],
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

const ZOOM: Hint = Hint {
    keys: &["⌘+", "⌘−"],
    does: "zoom",
    kind: HintKind::Acts,
};

const COPY: Hint = Hint {
    keys: &["⌘C"],
    does: "copy",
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
    let folder = files.at.and_then(|at| {
        let tree = &files.tree;
        let (row, _) = tree.in_sight(tree.sight_of(at)?)?;
        match (files.options.file_tree, row) {
            (FileTree::Hidden, _) => None,
            (FileTree::Shown, TreeRow::Folder(_)) => Some(EXPAND_FOLDER),
            (FileTree::Shown, TreeRow::File(file)) => (file.depth > 0).then_some(COLLAPSE_FOLDER),
        }
    });
    let tree = match files.options.file_tree {
        FileTree::Shown => HIDE_TREE,
        FileTree::Hidden => SHOW_TREE,
    };
    let scope = match files.options.scope {
        DiffScope::OneFile => ALL_FILES,
        DiffScope::AllFiles => ONE_FILE,
    };
    // Copying is offered while there is something to copy.
    let copy = files
        .selection
        .filter(|selection| !selection.is_empty())
        .map(|_| COPY);
    [NEXT_AND_PREVIOUS_FILE]
        .into_iter()
        .chain(fold)
        .chain(folder)
        .chain([tree, scope, ZOOM])
        .chain(copy)
        .collect()
}
