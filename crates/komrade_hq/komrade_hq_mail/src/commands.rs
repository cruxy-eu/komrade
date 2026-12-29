//! The commands of the mail by their names, with their keys, and the keys of its search field.

use komrade_hq_shell::{
    Binding, Focus, Group, Kind, Named, Offer, Symbol, bound_to, command_for, offered,
};

use crate::answering::{ReplyTo, option_of};
use crate::list::Filter;
use crate::state::{MailCommand, MailState};

/// Every named command of the mail. They are for the mail in sight, and its keys work while the keys are in it.
pub const COMMANDS: &[Named<MailCommand, MailState>] = &[
    Named::new(
        "Next safehouse",
        Group::WalkieTalkie,
        Kind::Moves,
        MailCommand::Next,
        lists_something,
    )
    .with_keys("J ↓", &["j", "down"])
    .repeating(),
    Named::new(
        "Previous safehouse",
        Group::WalkieTalkie,
        Kind::Moves,
        MailCommand::Previous,
        lists_something,
    )
    .with_keys("K ↑", &["k", "up"])
    .repeating(),
    Named::new(
        "Read the safehouse",
        Group::WalkieTalkie,
        Kind::Moves,
        MailCommand::OpenSelected,
        lists_something,
    )
    .with_keys("↵", &["enter"]),
    Named::new(
        "Search the mail",
        Group::WalkieTalkie,
        Kind::Moves,
        MailCommand::OpenSearch,
        is_in_sight,
    )
    .with_symbol(Symbol::Search)
    .with_keys("/", &["/"]),
    Named::new(
        "End the search of the mail",
        Group::WalkieTalkie,
        Kind::Moves,
        MailCommand::CloseSearch,
        MailState::is_searching,
    )
    .with_keys("esc", &["escape"]),
    Named::new(
        "Answer in my own words",
        Group::WalkieTalkie,
        Kind::Acts,
        MailCommand::Reply(ReplyTo::TheNext),
        |mail: &MailState| mail.next_to_reply_to().is_some(),
    )
    .with_keys("M", &["m"]),
    // It stands for every number, and none of them is for the palette.
    Named::new(
        "Choose an answer",
        Group::WalkieTalkie,
        Kind::Acts,
        MailCommand::ChooseOption { number: 1 },
        |_| false,
    )
    .with_keys("1 – 8", &["1"]),
    Named::new(
        "Go to the workspace of the safehouse",
        Group::WalkieTalkie,
        Kind::Often,
        MailCommand::GoToWorkspace,
        |mail: &MailState| mail.workspace_of_the_open().is_some(),
    )
    .with_symbol(Symbol::Workspace)
    .with_keys("G W", &["g w"]),
    Named::new(
        "Mail: Unread",
        Group::WalkieTalkie,
        Kind::Acts,
        MailCommand::Show {
            filter: Filter::Unread,
        },
        is_in_sight,
    )
    .with_symbol(Symbol::Filter),
    Named::new(
        "Mail: Waits for me",
        Group::WalkieTalkie,
        Kind::Acts,
        MailCommand::Show {
            filter: Filter::WaitsForMe,
        },
        is_in_sight,
    )
    .with_symbol(Symbol::Filter),
    Named::new(
        "Mail: All",
        Group::WalkieTalkie,
        Kind::Acts,
        MailCommand::Show {
            filter: Filter::All,
        },
        is_in_sight,
    )
    .with_symbol(Symbol::Filter),
];

/// The keys that leave the search field of the mail.
pub const FIELD_KEYS: [Binding<MailCommand>; 3] = [
    Binding {
        key: "enter",
        focus: Focus::TextInPlace,
        command: MailCommand::KeepSearch,
    },
    Binding {
        key: "down",
        focus: Focus::TextInPlace,
        command: MailCommand::KeepSearch,
    },
    Binding {
        key: "escape",
        focus: Focus::TextInPlace,
        command: MailCommand::CloseSearch,
    },
];

fn is_in_sight(mail: &MailState) -> bool {
    mail.view().list.is_some()
}

fn lists_something(mail: &MailState) -> bool {
    let list = mail.view().list.as_ref();
    list.is_some_and(|it| !it.rows.is_empty())
}

impl MailState {
    /// The command that `key` runs while the keys are in the mail, at `focus`. Those of a reply come first while I am at
    /// one. Escape runs none in the window when there is no reply and no search to end, so something else may want it.
    pub fn command_for(&self, key: &str, focus: Focus) -> Option<MailCommand> {
        if !is_in_sight(self) {
            return None;
        }
        if self.is_at_a_reply()
            && matches!(focus, Focus::Commands | Focus::Tab | Focus::TextInPlace)
        {
            match key {
                "enter" => return Some(MailCommand::Send),
                "escape" => return Some(MailCommand::LeaveReply),
                _ if self.is_writing() => return None,
                _ => {}
            }
        }
        let is_in_a_field = matches!(focus, Focus::Text | Focus::TextInPlace);
        if let Some(number) = option_of(key).filter(|_| !is_in_a_field) {
            let is_there = self.asks_with_option(number).is_some();
            return is_there.then_some(MailCommand::ChooseOption { number });
        }
        let command =
            command_for(COMMANDS, key, focus).or_else(|| bound_to(&FIELD_KEYS, key, focus))?;
        let can_be_done = match command {
            MailCommand::CloseSearch => self.is_searching(),
            MailCommand::Reply(_) => self.next_to_reply_to().is_some(),
            _ => true,
        };
        can_be_done.then_some(command)
    }

    /// The commands that can be done now, as the palette offers them.
    pub fn commands(&self) -> Vec<Offer<MailCommand>> {
        offered(COMMANDS, self)
    }
}
