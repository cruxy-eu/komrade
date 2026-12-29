//! The commands of the questions by their names, with their keys.

use komrade_hq_shell::{Focus, Group, Kind, Named, Offer, Symbol, command_for, offered};

use crate::state::{Filter, QuestionsCommand, QuestionsState, Shown};

/// Every named command of the questions. They are for the screen, and its keys work while the keys are in it.
pub const COMMANDS: &[Named<QuestionsCommand, QuestionsState>] = &[
    Named::new(
        "Next question",
        Group::Questions,
        Kind::Moves,
        QuestionsCommand::Next,
        has_rows,
    )
    .with_keys("J ↓", &["j", "down"])
    .repeating(),
    Named::new(
        "Previous question",
        Group::Questions,
        Kind::Moves,
        QuestionsCommand::Previous,
        has_rows,
    )
    .with_keys("K ↑", &["k", "up"])
    .repeating(),
    Named::new(
        "This question in the Briefing, and back",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::ToggleBriefing,
        |it: &QuestionsState| {
            it.shown() == Shown::Briefing || it.view().filter == Filter::Open && has_rows(it)
        },
    )
    .with_keys("B", &["b"]),
    Named::new(
        "What I decided",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::ToggleDecided,
        |it: &QuestionsState| it.shown() == Shown::List,
    )
    .with_keys("A", &["a"]),
    Named::new(
        "Go to the session that asks",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::GoToSession,
        |it: &QuestionsState| it.selected().is_some(),
    )
    .with_symbol(Symbol::Session)
    .with_keys("T", &["t"]),
];

fn has_rows(state: &QuestionsState) -> bool {
    !state.view().rows.is_empty()
}

impl QuestionsState {
    /// The command that `key` runs while the keys are on the screen, at `focus`, also when there is nothing to do it
    /// with: no other feature may have the key then.
    pub fn command_for(&self, key: &str, focus: Focus) -> Option<QuestionsCommand> {
        match self.shown() {
            Shown::List | Shown::Briefing if key == "enter" && focus == Focus::Tab => {
                Some(QuestionsCommand::GoOn)
            }
            Shown::List | Shown::Briefing => command_for(COMMANDS, key, focus),
            Shown::BehindAnotherPlace | Shown::Away => None,
        }
    }

    /// The commands that can be done now, as the palette offers them.
    pub fn commands(&self) -> Vec<Offer<QuestionsCommand>> {
        match self.shown() {
            Shown::List | Shown::Briefing => offered(COMMANDS, self),
            Shown::BehindAnotherPlace | Shown::Away => Vec::new(),
        }
    }
}
