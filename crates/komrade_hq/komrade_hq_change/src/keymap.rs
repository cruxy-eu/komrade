//! The keys of a change: which key runs which of its commands, and the hints that name them.

use komrade_hq_shell::{Binding, Focus, Hint, HintKind};

use crate::state::ChangeCommand;
use crate::view::ChangeView;

/// Every key of a change. The bindings are fixed.
pub const KEYMAP: [Binding<ChangeCommand>; 2] = [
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
];

const NEXT_AND_PREVIOUS_FILE: Hint = Hint {
    keys: &["N", "P"],
    does: "next/prev file",
    kind: HintKind::Moves,
};

/// The hints of a change while the keys are at `focus`, over what the window shows of it.
pub(crate) fn hints(focus: Focus, view: &ChangeView) -> Vec<Hint> {
    match (focus, view) {
        (Focus::Commands, ChangeView::Files(_)) => vec![NEXT_AND_PREVIOUS_FILE],
        (Focus::Commands | Focus::Text, _) => Vec::new(),
    }
}
