//! The commands of the inbox by their names, with their keys, and the keys of its search field.

use komrade_hq_shell::{Binding, Focus, Group, Kind, Named, Symbol, bound_to, command_for};

use crate::ending::{self, WorkspaceEnd};
use crate::state::{InboxCommand, InboxState};
use crate::view::InboxView;

/// The keys of `command` as their caps read, or nothing when it has none.
pub(crate) fn caps_of(command: &InboxCommand) -> &'static str {
    let named = COMMANDS.iter().find(|named| named.command == *command);
    named.map_or("", |named| named.caps)
}

/// Every named command of the inbox. The keys are fixed.
pub const COMMANDS: &[Named<InboxCommand, InboxState>] = &[
    Named::new(
        "Search the list",
        Group::GoTo,
        Kind::Moves,
        InboxCommand::OpenSearch,
        |_| true,
    )
    .with_symbol(Symbol::Search)
    .with_keys("/", &["/"]),
    Named::new(
        "End the search",
        Group::GoTo,
        Kind::Moves,
        InboxCommand::CloseSearch,
        |inbox: &InboxState| inbox.view().search.is_some(),
    )
    .with_keys("esc", &["escape"]),
    Named::new(
        "Next in the list",
        Group::GoTo,
        Kind::Moves,
        InboxCommand::NextRow,
        lists_something,
    )
    .with_keys("J ↓", &["j", "down"])
    .repeating(),
    Named::new(
        "Previous in the list",
        Group::GoTo,
        Kind::Moves,
        InboxCommand::PreviousRow,
        lists_something,
    )
    .with_keys("K ↑", &["k", "up"])
    .repeating(),
    Named::new(
        "Next workspace",
        Group::GoTo,
        Kind::Moves,
        InboxCommand::NextWorkspace,
        lists_something,
    )
    .with_keys("⌘]", &["cmd-]"])
    .repeating(),
    Named::new(
        "Previous workspace",
        Group::GoTo,
        Kind::Moves,
        InboxCommand::PreviousWorkspace,
        lists_something,
    )
    .with_keys("⌘[", &["cmd-["])
    .repeating(),
    Named::new(
        "Open the workspace, or fold the heading",
        Group::GoTo,
        Kind::Moves,
        InboxCommand::OpenSelected,
        |inbox: &InboxState| {
            let left_out = inbox.view().left_out;
            is_at_a_heading(inbox)
                || inbox.view().main.is_some()
                || left_out.is_some_and(|line| line.selected)
        },
    )
    .with_keys("↵", &["enter"]),
    Named::new(
        "Collapse the heading, or go to it",
        Group::GoTo,
        Kind::Moves,
        InboxCommand::CollapseOrLeave,
        lists_something,
    )
    .with_keys("←", &["left"]),
    Named::new(
        "Expand the heading",
        Group::GoTo,
        Kind::Moves,
        InboxCommand::Expand,
        is_at_a_heading,
    )
    .with_keys("→", &["right"]),
    Named::new(
        "Filter: Inbox",
        Group::GoTo,
        Kind::Often,
        InboxCommand::ToggleInbox,
        |_| true,
    )
    .with_symbol(Symbol::Filter)
    .with_keys("G I", &["g i"]),
    Named::new(
        "New workspace",
        Group::Workspace,
        Kind::Often,
        InboxCommand::StartWork,
        |_| true,
    )
    .with_symbol(Symbol::New)
    .with_keys("N", &["n"]),
    Named::new(
        "New workspace next to the open one",
        Group::Workspace,
        Kind::Acts,
        InboxCommand::StartWorkBesideTheOpen,
        |inbox: &InboxState| inbox.view().open.is_some(),
    )
    .with_symbol(Symbol::New)
    .with_keys("⌘N", &["cmd-n"])
    .in_fields_too(),
    Named::new(
        "Adopt a worktree",
        Group::Workspace,
        Kind::Acts,
        InboxCommand::OpenNotAdoptedHere,
        |inbox: &InboxState| {
            let mut groups = inbox.view().groups.iter();
            groups.any(|group| group.not_adopted.is_some())
        },
    )
    .with_symbol(Symbol::Workspace)
    .with_keys("U", &["u"]),
    Named::new(
        "Archive the workspace…",
        Group::Workspace,
        Kind::Acts,
        InboxCommand::AskToEnd {
            end: WorkspaceEnd::Archive,
        },
        may_end,
    ),
    Named::new(
        "Remove the workspace…",
        Group::Workspace,
        Kind::Acts,
        InboxCommand::AskToEnd {
            end: WorkspaceEnd::Remove,
        },
        may_end,
    ),
    Named::new(
        "Collapse or expand the heading",
        Group::Workspace,
        Kind::Moves,
        InboxCommand::ToggleSelectedHeading,
        is_at_a_heading,
    )
    .with_keys("Space", &["space"]),
    Named::new(
        "Next repository",
        Group::Changes,
        Kind::Moves,
        InboxCommand::NextRepository,
        |inbox: &InboxState| inbox.view().repositories > 1,
    )
    .with_keys("E", &["e"]),
];

/// The keys that leave the search field of the inbox, the one text field of the list.
pub const FIELD_KEYS: [Binding<InboxCommand>; 3] = [
    Binding {
        key: "enter",
        focus: Focus::Text,
        command: InboxCommand::KeepSearch,
    },
    Binding {
        key: "down",
        focus: Focus::Text,
        command: InboxCommand::KeepSearch,
    },
    Binding {
        key: "escape",
        focus: Focus::Text,
        command: InboxCommand::CloseSearch,
    },
];

fn lists_something(inbox: &InboxState) -> bool {
    !inbox.view().groups.is_empty()
}

fn may_end(inbox: &InboxState) -> bool {
    ending::may_end(inbox).is_some()
}

fn is_at_a_heading(inbox: &InboxState) -> bool {
    let mut headings = inbox.view().groups.iter().flat_map(|it| it.headings());
    headings.any(|heading| heading.selected)
}

impl InboxState {
    /// The command that `key` runs while the keys are in a place that is in front of the tabs, at `focus`. The list is
    /// next to it, so those work that are about none of its lines.
    pub fn command_in_a_place(&self, key: &str, focus: Focus) -> Option<InboxCommand> {
        let command = self.command_for(key, focus)?;
        let is_about_no_line = matches!(
            command,
            InboxCommand::ToggleInbox
                | InboxCommand::StartWork
                | InboxCommand::StartWorkBesideTheOpen
                | InboxCommand::OpenNotAdoptedHere
                | InboxCommand::NextWorkspace
                | InboxCommand::PreviousWorkspace
        );
        is_about_no_line.then_some(command)
    }
}

/// The command that `key` runs in the inbox as `view` shows it, while the keys are at `focus`. Escape runs none when
/// there is no search to end, so something else may want it.
pub(crate) fn command_in(view: &InboxView, key: &str, focus: Focus) -> Option<InboxCommand> {
    let command =
        command_for(COMMANDS, key, focus).or_else(|| bound_to(&FIELD_KEYS, key, focus))?;
    let ends_no_search = command == InboxCommand::CloseSearch && view.search.is_none();
    (!ends_no_search).then_some(command)
}
