//! Taking back what I set in the window and setting it again: the commands of it, over the one history of the window.

use komrade_hq_change::ChangeInput;
use komrade_hq_questions::{ItemId, QuestionsCommand, QuestionsInput};
use komrade_hq_shell::{Focus, Group, Kind, Named, Undo, command_for};

use crate::hq::{Command, Hq, Routed};

/// What I do with the history of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryCommand {
    Undo,
    Redo,
}

pub const COMMANDS: &[Named<HistoryCommand, Hq>] = &[
    Named::new(
        "Undo",
        Group::Window,
        Kind::Often,
        HistoryCommand::Undo,
        Hq::can_undo,
    )
    .with_keys("⌘Z", &["cmd-z"]),
    Named::new(
        "Redo",
        Group::Window,
        Kind::Often,
        HistoryCommand::Redo,
        Hq::can_redo,
    )
    .with_keys("⇧⌘Z", &["cmd-shift-z"]),
];

impl Hq {
    /// Whether `⌘Z` does something, or says why not.
    fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// What `key` does to the history. While I type in a session or in a field, it is about the text there.
    pub(crate) fn of_the_history(&self, key: &str, focus: Focus) -> Option<Command> {
        let is_about_the_window = match focus {
            Focus::Commands | Focus::Tab => true,
            Focus::Session | Focus::Text | Focus::TextInPlace | Focus::Menu => false,
        };
        let command = is_about_the_window.then(|| command_for(COMMANDS, key, focus));
        let command = command.flatten().filter(|it| match it {
            HistoryCommand::Undo => self.can_undo(),
            HistoryCommand::Redo => self.can_redo(),
        });
        command.map(Command::History)
    }

    /// What the feature does that takes it back, or sets it again.
    pub(crate) fn goes_through_the_history(&mut self, command: HistoryCommand) -> Option<Routed> {
        let questions = |command| Routed::Questions(QuestionsInput::Command(command));
        Some(match command {
            HistoryCommand::Redo => {
                let sends = Box::new(self.history.redo()?);
                Routed::Change(ChangeInput::Sets(sends))
            }
            HistoryCommand::Undo => match self.history.undo()? {
                Undo::Answer(question) => {
                    questions(QuestionsCommand::TakeBack(ItemId::Question(question)))
                }
                Undo::Part(question) => questions(QuestionsCommand::TakeBackAPart(question)),
                Undo::Send(sends) => Routed::Change(ChangeInput::Sets(Box::new(sends))),
                Undo::WhenAnswered(step) => Routed::Change(ChangeInput::TakeBack(step)),
            },
        })
    }
}
