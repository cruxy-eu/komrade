//! The commands of the Hotline by their names, with their keys.

use komrade_hq_shell::{Focus, Group, Kind, Named, Offer, Symbol, command_for, offered};

use crate::item::Item;
use crate::state::{HotlineCommand, HotlineState, Shown};

/// Every named command of the Hotline. They are for the place, and its keys work while the keys are in it.
pub const COMMANDS: &[Named<HotlineCommand, HotlineState>] = &[
    Named::new(
        "Next question",
        Group::Hotline,
        Kind::Moves,
        HotlineCommand::Next,
        |it: &HotlineState| it.selected().is_some(),
    )
    .with_keys("J ↓", &["j", "down"])
    .repeating(),
    Named::new(
        "Previous question",
        Group::Hotline,
        Kind::Moves,
        HotlineCommand::Previous,
        |it: &HotlineState| it.selected().is_some(),
    )
    .with_keys("K ↑", &["k", "up"])
    .repeating(),
    Named::new(
        "Open the question in its safehouse",
        Group::Hotline,
        Kind::Often,
        HotlineCommand::OpenSelected,
        |it: &HotlineState| {
            let selected = it.selected();
            selected.is_some_and(|it| !matches!(it.item, Item::Permission(_)))
        },
    )
    .with_symbol(Symbol::WalkieTalkie)
    .with_keys("↵", &["enter"]),
    Named::new(
        "Go to the session that asks",
        Group::Hotline,
        Kind::Often,
        HotlineCommand::GoToSession,
        |it: &HotlineState| it.selected().is_some_and(|it| it.item.session().is_some()),
    )
    .with_symbol(Symbol::Session)
    .with_keys("T", &["t"]),
];

impl HotlineState {
    /// The command that `key` runs while the keys are in the place, at `focus`, also when there is nothing to do it
    /// with: no other feature may have the key then.
    pub fn command_for(&self, key: &str, focus: Focus) -> Option<HotlineCommand> {
        match self.shown() {
            Shown::InFront => command_for(COMMANDS, key, focus),
            Shown::BehindAnotherPlace | Shown::Away => None,
        }
    }

    /// The commands that can be done now, as the palette offers them.
    pub fn commands(&self) -> Vec<Offer<HotlineCommand>> {
        match self.shown() {
            Shown::InFront => offered(COMMANDS, self),
            Shown::BehindAnotherPlace | Shown::Away => Vec::new(),
        }
    }
}
