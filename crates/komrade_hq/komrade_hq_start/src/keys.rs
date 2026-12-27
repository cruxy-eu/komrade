//! The keys of the dialog. It has them all while it is open, also while they are in one of its fields.

use komrade_hq_shell::{Binding, Focus};

use crate::state::StartCommand;

const fn key(key: &'static str, command: StartCommand) -> Binding<StartCommand> {
    Binding {
        key,
        focus: Focus::Menu,
        command,
    }
}

pub const KEYS: [Binding<StartCommand>; 7] = [
    key("escape", StartCommand::Leave),
    key("cmd-enter", StartCommand::Create),
    key("enter", StartCommand::Enter),
    key("down", StartCommand::Next),
    key("up", StartCommand::Previous),
    key("tab", StartCommand::NextField),
    key("shift-tab", StartCommand::PreviousField),
];

/// Whether `command` goes on while I hold its key: only one that goes one further does.
pub fn repeats(command: &StartCommand) -> bool {
    matches!(command, StartCommand::Next | StartCommand::Previous)
}
