//! The commands of the questions by their names, with their keys.

use komrade_hq_shell::{Focus, Group, Kind, Named, Offer, Symbol, command_for, offered};

use crate::code::Sideways;
use crate::state::{Another, Filter, QuestionsCommand, QuestionsState, RowView, Shown};
use crate::writing::Saying;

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
        |it: &QuestionsState| match (it.shown(), it.view().filter) {
            (Shown::Briefing, _) => true,
            (Shown::List | Shown::BehindAnotherPlace | Shown::Away, Filter::Open) => has_rows(it),
            (Shown::List | Shown::BehindAnotherPlace | Shown::Away, Filter::Decided) => false,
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
        "You decide",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::Say(Saying::YouDecide),
        |it: &QuestionsState| can_say(it, Saying::YouDecide),
    )
    .with_keys("D", &["d"]),
    Named::new(
        "Explain it, and ask me again",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::Say(Saying::Explain),
        |it: &QuestionsState| can_say(it, Saying::Explain),
    )
    .with_keys("P", &["p"]),
    Named::new(
        "Later, in an hour",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::Later,
        |it: &QuestionsState| takes_an_answer(it) && !it.is_changing(),
    )
    .with_keys("L", &["l"]),
    Named::new(
        "None of these",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::Say(Saying::NoneOfThese),
        |it: &QuestionsState| can_say(it, Saying::NoneOfThese),
    )
    .with_keys("0", &["0"]),
    Named::new(
        "Write an answer of my own",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::EnterField,
        takes_an_answer,
    )
    .with_keys("M", &["m"]),
    Named::new(
        "Change my answer",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::Change,
        |it: &QuestionsState| {
            let selected = it.selected().filter(|_| it.shows_the_question());
            selected.is_some_and(|it| it.another == Another::Offered)
        },
    )
    .with_keys("C", &["c"]),
    Named::new(
        "Delete this question for good",
        Group::Questions,
        Kind::Acts,
        QuestionsCommand::Delete,
        |it: &QuestionsState| it.can_be_deleted().is_some(),
    )
    .with_keys("⌫", &["backspace"]),
    Named::new(
        "Go to the other answer",
        Group::Questions,
        Kind::Moves,
        QuestionsCommand::OtherAnswer,
        QuestionsState::is_asked_to_delete,
    )
    .with_keys("⇥", &["tab", "shift-tab"]),
    Named::new(
        "Go to the session that asks",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::GoToSession,
        |it: &QuestionsState| it.selected().is_some(),
    )
    .with_symbol(Symbol::Session)
    .with_keys("T", &["t"]),
    Named::new(
        "All of the code, or its first lines",
        Group::Questions,
        Kind::Often,
        QuestionsCommand::ToggleCode,
        |it: &QuestionsState| it.has_more_code().is_some(),
    )
    .with_keys("Space", &["space"]),
    Named::new(
        "Scroll the code to the left",
        Group::Questions,
        Kind::Moves,
        QuestionsCommand::ScrollCode(Sideways::Left),
        |it: &QuestionsState| it.has_code().is_some(),
    )
    .with_keys("←", &["left"])
    .repeating(),
    Named::new(
        "Scroll the code to the right",
        Group::Questions,
        Kind::Moves,
        QuestionsCommand::ScrollCode(Sideways::Right),
        |it: &QuestionsState| it.has_code().is_some(),
    )
    .with_keys("→", &["right"])
    .repeating(),
];

fn has_rows(state: &QuestionsState) -> bool {
    !state.view().rows.is_empty()
}

fn takes_an_answer(state: &QuestionsState) -> bool {
    state.shows_the_question() && state.selected().is_some_and(RowView::takes_an_answer)
}

fn can_say(state: &QuestionsState, saying: Saying) -> bool {
    let selected = state.selected().filter(|_| takes_an_answer(state));
    selected.is_some_and(|it| it.question.takes(saying))
}

/// The number that `key` answers with.
fn number_of(key: &str) -> Option<usize> {
    let number = key.parse().ok()?;
    (key.len() == 1 && (1..=8).contains(&number)).then_some(number)
}

impl QuestionsState {
    /// The command that `key` runs while the keys are on the screen, at `focus`, also when there is nothing to do it
    /// with: no other feature may have the key then.
    pub fn command_for(&self, key: &str, focus: Focus) -> Option<QuestionsCommand> {
        match (self.shown(), focus) {
            (Shown::List | Shown::Briefing, Focus::TextInPlace) => match key {
                "enter" => Some(QuestionsCommand::Submit),
                "escape" => Some(QuestionsCommand::LeaveField),
                _ => None,
            },
            (Shown::List | Shown::Briefing, Focus::Tab) if key == "enter" => {
                Some(QuestionsCommand::GoOn)
            }
            (Shown::List | Shown::Briefing, _) => {
                let number = number_of(key).filter(|_| focus == Focus::Tab);
                let number = number.map(QuestionsCommand::Choose);
                number.or_else(|| command_for(COMMANDS, key, focus))
            }
            (Shown::BehindAnotherPlace | Shown::Away, _) => None,
        }
    }

    /// The command that `key` runs when nobody else has it, before it leaves the screen: from another answer back to the one
    /// that counts, from a question that I am asked to delete, and from a question back to the table.
    pub fn goes_back_by(&self, key: &str) -> Option<QuestionsCommand> {
        let is_at_one = self.shown() == Shown::List && self.selected().is_some();
        let is_it = key == "escape" && is_at_one && self.shows_the_question();
        is_it.then(|| match (self.is_asked_to_delete(), self.is_changing()) {
            (true, _) => QuestionsCommand::KeepIt,
            (false, true) => QuestionsCommand::LeaveChange,
            (false, false) => QuestionsCommand::ShowTable,
        })
    }

    /// The commands that can be done now, as the palette offers them.
    pub fn commands(&self) -> Vec<Offer<QuestionsCommand>> {
        match self.shown() {
            Shown::List | Shown::Briefing => offered(COMMANDS, self),
            Shown::BehindAnotherPlace | Shown::Away => Vec::new(),
        }
    }
}
