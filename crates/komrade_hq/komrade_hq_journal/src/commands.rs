//! The commands of the journal by their names, with their keys.

use komrade_hq_shell::{
    Binding, Focus, Group, Kind, Named, Offer, Symbol, bound_to, command_for, offered,
};

use crate::filter::Column;
use crate::state::{JournalCommand, JournalState};
use crate::ways::Way;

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
        "Go to the safehouse of the entry",
        Group::Journal,
        Kind::Often,
        JournalCommand::GoTo(Way::Safehouse),
        |journal: &JournalState| journal.leads(Way::Safehouse).is_some(),
    )
    .with_symbol(Symbol::WalkieTalkie)
    .with_keys("G M", &["g m"]),
    Named::new(
        "Go to the session of the entry",
        Group::Journal,
        Kind::Often,
        JournalCommand::GoTo(Way::Session),
        |journal: &JournalState| journal.leads(Way::Session).is_some(),
    )
    .with_symbol(Symbol::Session)
    .with_keys("G S", &["g s"]),
    Named::new(
        "Go to the changes of the entry",
        Group::Journal,
        Kind::Often,
        JournalCommand::GoTo(Way::Changes),
        |journal: &JournalState| journal.leads(Way::Changes).is_some(),
    )
    .with_symbol(Symbol::PullRequest)
    .with_keys("G C", &["g c"]),
    Named::new(
        "Go to the workspace of the entry",
        Group::Journal,
        Kind::Often,
        JournalCommand::GoTo(Way::Workspace),
        |journal: &JournalState| journal.leads(Way::Workspace).is_some(),
    )
    .with_symbol(Symbol::Workspace)
    .with_keys("G W", &["g w"]),
    Named::new(
        "Facts or everything",
        Group::Journal,
        Kind::Moves,
        JournalCommand::ShowTheOther,
        JournalState::is_in_front,
    )
    .with_symbol(Symbol::Filter)
    .with_keys("A", &["a"]),
    Named::new(
        "What a forge was asked",
        Group::Journal,
        Kind::Moves,
        JournalCommand::ShowNextForge,
        JournalState::knows_a_forge,
    ),
    Named::new(
        "Filter the journal by words",
        Group::Journal,
        Kind::Moves,
        JournalCommand::GoToWords,
        JournalState::is_in_front,
    )
    .with_symbol(Symbol::Search)
    .with_keys("/", &["/"]),
    Named::new(
        "Filter the journal by who did it",
        Group::Journal,
        Kind::Moves,
        JournalCommand::OpenMenu(Column::Who),
        JournalState::has_menus,
    )
    .with_symbol(Symbol::Filter),
    Named::new(
        "Filter the journal by what happened",
        Group::Journal,
        Kind::Moves,
        JournalCommand::OpenMenu(Column::What),
        JournalState::has_menus,
    )
    .with_symbol(Symbol::Filter),
    Named::new(
        "Filter the journal by where it was",
        Group::Journal,
        Kind::Moves,
        JournalCommand::OpenMenu(Column::Where),
        JournalState::has_menus,
    )
    .with_symbol(Symbol::Filter),
    Named::new(
        "End the filter of the journal",
        Group::Journal,
        Kind::Moves,
        JournalCommand::Widen,
        |journal: &JournalState| {
            journal.is_in_front() && journal.is_narrowed() && !journal.is_at_an_entry()
        },
    )
    .with_symbol(Symbol::Filter)
    .with_keys("esc", &["escape"]),
    Named::new(
        "Back to the journal",
        Group::Journal,
        Kind::Moves,
        JournalCommand::BackToTheJournal,
        |journal: &JournalState| {
            journal.is_in_front()
                && journal.lists_a_forge()
                && !journal.is_narrowed()
                && !journal.is_at_an_entry()
        },
    )
    .with_keys("esc", &["escape"]),
];

/// The keys that leave the field of the words.
pub const FIELD_KEYS: [Binding<JournalCommand>; 3] = [
    Binding {
        key: "enter",
        focus: Focus::TextInPlace,
        command: JournalCommand::KeepWords,
    },
    Binding {
        key: "down",
        focus: Focus::TextInPlace,
        command: JournalCommand::KeepWords,
    },
    Binding {
        key: "escape",
        focus: Focus::TextInPlace,
        command: JournalCommand::DropWords,
    },
];

impl JournalState {
    /// The command that `key` runs while the keys are in the place, at `focus`. One that cannot be done now runs none, so
    /// that escape leaves the place once there is no entry to leave.
    pub fn command_for(&self, key: &str, focus: Focus) -> Option<JournalCommand> {
        match focus {
            Focus::TextInPlace => return bound_to(&FIELD_KEYS, key, focus),
            Focus::Tab if self.view().menu.is_some() => return in_a_menu(key),
            Focus::Tab | Focus::Commands | Focus::Session | Focus::Text | Focus::Menu => {}
        }
        let mut can_be_done = COMMANDS.iter().filter(|named| (named.when)(self));
        can_be_done.find_map(|named| command_for(std::slice::from_ref(named), key, focus))
    }

    /// The commands that can be done now, as the palette offers them.
    pub fn commands(&self) -> Vec<Offer<JournalCommand>> {
        offered(COMMANDS, self)
    }
}

/// While a menu is open it has the keys of the list.
fn in_a_menu(key: &str) -> Option<JournalCommand> {
    match key {
        "j" | "down" => Some(JournalCommand::NextLine),
        "k" | "up" => Some(JournalCommand::PreviousLine),
        "enter" => Some(JournalCommand::ChooseTheLine),
        "escape" => Some(JournalCommand::CloseMenu),
        _ => None,
    }
}
