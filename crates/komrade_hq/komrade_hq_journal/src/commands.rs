//! The commands of the journal by their names, with their keys.

use komrade_hq_shell::{Focus, Group, Kind, Named, Offer, Symbol, command_for, offered};

use crate::state::{JournalCommand, JournalState};

/// Every named command of the journal. They are for the place in front, and its keys work while the keys are in it.
pub const COMMANDS: &[Named<JournalCommand, JournalState>] = &[
    Named::new(
        "Next entry",
        Group::Journal,
        Kind::Moves,
        JournalCommand::Next,
        JournalState::lists_something,
    )
    .with_keys("J ↓", &["j", "down"])
    .repeating(),
    Named::new(
        "Previous entry",
        Group::Journal,
        Kind::Moves,
        JournalCommand::Previous,
        JournalState::lists_something,
    )
    .with_keys("K ↑", &["k", "up"])
    .repeating(),
    Named::new(
        "Open or close the entry",
        Group::Journal,
        Kind::Moves,
        JournalCommand::OpenOrClose,
        JournalState::is_at_an_entry,
    )
    .with_keys("↵", &["enter"]),
    Named::new(
        "Leave the entry",
        Group::Journal,
        Kind::Moves,
        JournalCommand::Leave,
        JournalState::is_at_an_entry,
    )
    .with_keys("esc", &["escape"]),
    Named::new(
        "Go to the newest entry",
        Group::Journal,
        Kind::Moves,
        JournalCommand::GoToTheNewest,
        JournalState::lists_something,
    ),
    Named::new(
        "Go to the workspace of the entry",
        Group::Journal,
        Kind::Often,
        JournalCommand::GoToWorkspace,
        |journal: &JournalState| journal.workspace_of_the_selected().is_some(),
    )
    .with_symbol(Symbol::Workspace)
    .with_keys("G W", &["g w"]),
];

impl JournalState {
    /// The command that `key` runs while the keys are in the place, at `focus`. One that cannot be done now runs none, so
    /// that escape leaves the place once there is no entry to leave.
    pub fn command_for(&self, key: &str, focus: Focus) -> Option<JournalCommand> {
        let command = command_for(COMMANDS, key, focus)?;
        let named = COMMANDS.iter().find(|named| named.command == command)?;
        (named.when)(self).then_some(command)
    }

    /// The commands that can be done now, as the palette offers them.
    pub fn commands(&self) -> Vec<Offer<JournalCommand>> {
        offered(COMMANDS, self)
    }
}
