//! The state of one window that no feature owns.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use komrade_control_api::StreamMessage;
use komrade_kernel::{ProjectName, SessionId, WorkspaceAddress};
use komrade_workspaces_api::{ChangeLayoutError, LayoutChange};

use crate::commands::{Group, KeyLine, Kind, Named, command_for};
use crate::keymap::Focus;
use crate::layout::{InFront, LayoutAnswer, LayoutMessage};
use crate::menu::{Chosen, MenuAt, MenuCommand, MenuLine, SessionMenu, SessionMenuView};
use crate::names::{ChangeRef, RowId};
use crate::new_tab;
use crate::palette::{Done, Offer, Page, Palette, PaletteCommand, PaletteView, Symbol, Then};
use crate::panes::{PaneId, Room, Way};
use crate::tabs::{
    AllTabs, Answer, DragCommand, EndsWithIt, Failure, KeysGo, Loading, NewSession, OpenWorkspace,
    SessionName, SessionStart, StartAnswer, StartedBy, Tab, TabCommand, TabsEvent, TabsView,
};
use crate::toasts::{Asks, ShownToast, Toast, ToastCommand, ToastId, ToastSubject, Toasts};
use crate::words;

/// A moment. Review writes its moments as the same type.
pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// A screen of the app: what fills the main area, next to the list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Screen {
    /// The tabs of the selected workspace.
    #[default]
    Workspace,
    /// The place that has my mail. It covers the tabs, which are as I left them once it is gone.
    WalkieTalkie,
    /// The place where I answer what agents ask me. It has a list of its own, which takes the place of the one at the left.
    Questions,
    /// One of those questions, which fills the window, and then the next one.
    Briefing,
    /// The place that says what happened.
    Journal,
}

impl Screen {
    /// Whether it is about no workspace, and covers the tabs.
    pub fn is_a_place(self) -> bool {
        self != Self::Workspace
    }

    /// Whether the list at the left is drawn next to it, when it is not hidden.
    pub fn has_the_list(self) -> bool {
        match self {
            Self::Workspace | Self::WalkieTalkie | Self::Journal => true,
            Self::Questions | Self::Briefing => false,
        }
    }
}

/// A live stream of the daemon that the app follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stream {
    /// The inbox of review.
    Inbox,
    /// The sessions of the machine.
    Sessions,
    /// The factories of the fleet and their projects.
    Fleet,
    /// How the tabs of each workspace are laid out in panes.
    Layouts,
    /// My own mailbox.
    Mail,
    /// What agents ask me.
    Questions,
    /// What happened. It is followed only while its place is in front.
    Journal,
    /// A change that the window looks at: one that the open workspace names. A workspace of several repositories names
    /// several. Each is followed for as long as the window looks at it.
    Change(ChangeRef),
}

/// Why a live stream did not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing answers on the daemon's socket.
    Unreachable,
    /// A daemon answers, and it serves no such stream that this app reads: the two are of different versions.
    NotServed,
    /// The daemon serves the stream, and does not know what the app asked to follow.
    /// Only the stream of a change is refused so, and the app asks again each time the inbox says more.
    NotKnown,
    /// The daemon serves the stream and cannot do so now, so the app tries again: it cannot read the questions or my
    /// mailbox, or it could not find out who asks for the stream of a subject.
    Closed,
    /// The daemon says more at once than the app takes. It would say as much again, so the app does not try again by
    /// itself.
    TooLarge,
}

/// How a live stream stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    /// The stream is open, and what it brought is as the daemon has it.
    Live,
    /// The stream is being opened. What the window holds is what it held last.
    Connecting,
    /// No daemon answers.
    NoDaemon,
    /// The daemon does not serve the stream as this app reads it.
    NotServed,
    /// The daemon does not know what the stream is about: a change that the window looks at.
    NotKnown,
    /// The daemon says more at once than the app takes.
    TooLarge,
}

/// Which head of a change counts as unread: the option "Unread counts" of Display options.
///
/// It travels with the follow of the inbox and of the change I look at, so the dots and the diff are about the same
/// head. An item and a change of the inbox name no head.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UnreadCounts {
    /// What is pushed: the head commit of the pull request of a change.
    #[default]
    Pushed,
    /// What is here: the commit that a checkout on the daemon's machine has the branch at.
    Here,
}

/// How long the selection stays on a row that I came to with a key before I chose it, and not only passed it. The
/// session in sight is attached to at that same moment.
pub const RESTS_AFTER: Duration = Duration::from_millis(250);

/// How long after their stream ended what the sessions do still counts, wherever it is shown. A daemon that starts again
/// is back before that, so nothing moves for it.
pub const SESSIONS_HOLD_FOR: Duration = Duration::from_secs(10);

/// Which projects a list is about, by the switch of factories.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Within {
    /// Every one, and what is in no project.
    #[default]
    Everything,
    /// These alone. What is in no project is not listed.
    Projects(BTreeSet<ProjectName>),
}

impl Within {
    /// Whether it has what is in `project`, or in none.
    pub fn has(&self, project: Option<&ProjectName>) -> bool {
        match self {
            Self::Everything => true,
            Self::Projects(projects) => project.is_some_and(|it| projects.contains(it)),
        }
    }
}

/// Whether I look at the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Attention {
    /// It is in front.
    #[default]
    InFront,
    /// It is behind another one, or another app is in front.
    Behind,
}

/// Who sends a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SentBy {
    /// I pressed a key or the mouse, or moved it on purpose.
    Me,
    /// The view says what is in sight, or what lies under the mouse, also when I do nothing.
    TheView,
}

/// Where I type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypedIn {
    TheSession,
    AField,
}

/// How I come to a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goes {
    /// The one that was in front is behind it then.
    On,
    /// To the one behind the one in front.
    Back,
}

/// Who moved the selection to a row. Only what I select myself is opened, and opening a change reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectedBy {
    /// I chose it: with a click, by going into it, or because the selection rested where my key brought it
    /// ([`RESTS_AFTER`]).
    Me,
    /// Nothing I chose: I only pass it with the keys so far, the row that was selected is not drawn any more, a row came
    /// to name another change, or a worktree that I chose to adopt is a workspace now.
    Itself,
}

/// The part of the window that the keys are in, also while something is open over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    /// The list, or its search field.
    List,
    /// The main area.
    Main,
}

/// Something I did that no feature runs, by a key or a click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellCommand {
    /// Do something with the tabs of the main area.
    Tabs(TabCommand),
    /// Drag a tab, or the line between two panes.
    Drag(DragCommand),
    /// Bring a screen to the front, with the keys in it. A workspace has them where they were before the place.
    Show(Screen),
    /// Bring this place to the front, or go back to where I came from when it is there.
    GoToOrLeave(Screen),
    /// Go from the place in front to where I came from.
    LeavePlace,
    /// Ask review to ask its forges now, as when the window comes to the front.
    Refresh,
    /// Open the palette on this page, or close it when it is open on it.
    Open(Page),
    /// Go to this pane, and open the menu of its "+".
    OpenNewTabIn(PaneId),
    /// Go to `session`, and open its menu.
    OpenSessionMenu { session: SessionId, at: MenuAt },
    /// Ask whether the session in front ends, in its menu.
    AskToEnd,
    /// Do something in the menu of a session that is open.
    Menu(MenuCommand),
    /// Open the list of every key, or close it.
    ToggleKeys,
    /// Hide the list at the left, or show it.
    ToggleList,
    /// Open the list of the factories that drops from their switch, or close it.
    ToggleFactories,
    /// Do something with a toast that is shown.
    Toast { id: ToastId, command: ToastCommand },
}

/// Whether a part of the window that a key hides is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Shown,
    Hidden,
}

/// What is open over the window, and has the keys until it closes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Over {
    #[default]
    Nothing,
    Palette(Palette),
    /// The menu of the session in front.
    SessionMenu(SessionMenu),
    /// The list of every key.
    Keys,
    /// The list of the factories.
    Factories,
    /// A dialog, which its feature holds and draws.
    Dialog,
}

/// Whether review is asking its sources because I asked it to, by a key or the palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refreshing {
    /// Nothing was asked, or the sources said how current they are since.
    Idle,
    /// A refresh was asked, and the sources said nothing since.
    Asking,
}

impl ShellCommand {
    /// Who sends it.
    pub fn sent_by(&self) -> SentBy {
        match self {
            Self::Toast { command, .. } => command.sent_by(),
            Self::Tabs(_)
            | Self::Drag(_)
            | Self::Show(_)
            | Self::GoToOrLeave(_)
            | Self::LeavePlace
            | Self::Refresh
            | Self::Open(_)
            | Self::OpenNewTabIn(_)
            | Self::OpenSessionMenu { .. }
            | Self::AskToEnd
            | Self::Menu(_)
            | Self::ToggleKeys
            | Self::ToggleList
            | Self::ToggleFactories => SentBy::Me,
        }
    }
}

impl ShellCommand {
    /// Whether it is about a tab or a pane that is in sight, so that it does nothing while a place covers them.
    fn is_about_what_the_tabs_show(&self) -> bool {
        match self {
            Self::Tabs(command) => command.is_about_what_is_in_sight(),
            Self::Open(page) => [Page::NEW_TAB, Page::FILES].contains(page),
            Self::OpenNewTabIn(_) | Self::OpenSessionMenu { .. } | Self::AskToEnd => true,
            // No key drags, and the menu of a session has keys of its own.
            Self::Drag(_)
            | Self::Menu(_)
            | Self::Show(_)
            | Self::GoToOrLeave(_)
            | Self::LeavePlace
            | Self::Refresh
            | Self::ToggleKeys
            | Self::ToggleList
            | Self::ToggleFactories
            | Self::Toast { .. } => false,
        }
    }
}

/// Every named command that no feature runs.
/// `R` alone is the seen mark, so a refresh is `⌘R`, which a text field has no use for.
pub const COMMANDS: &[Named<ShellCommand, Shell>] = &[
    // The palette does not offer itself.
    Named::new(
        "Command palette",
        Group::GoTo,
        Kind::Moves,
        ShellCommand::Open(Page::EVERYTHING),
        |_| false,
    )
    .with_keys("⌘K", &["cmd-k"])
    .in_fields_too(),
    Named::new(
        "Walkie Talkie",
        Group::GoTo,
        Kind::Often,
        ShellCommand::Show(Screen::WalkieTalkie),
        |shell: &Shell| shell.front != Screen::WalkieTalkie,
    )
    .with_symbol(Symbol::WalkieTalkie),
    Named::new(
        "Hotline",
        Group::GoTo,
        Kind::Often,
        ShellCommand::GoToOrLeave(Screen::Questions),
        |_| true,
    )
    .with_symbol(Symbol::Hotline)
    .with_keys("G H", &["g h"]),
    Named::new(
        "Briefing",
        Group::GoTo,
        Kind::Often,
        ShellCommand::GoToOrLeave(Screen::Briefing),
        |_| true,
    )
    .with_symbol(Symbol::Hotline)
    .with_keys("G B", &["g b"]),
    Named::new(
        "Journal",
        Group::GoTo,
        Kind::Often,
        ShellCommand::Show(Screen::Journal),
        |shell: &Shell| match shell.front {
            Screen::Journal => false,
            Screen::Workspace | Screen::WalkieTalkie | Screen::Questions | Screen::Briefing => true,
        },
    )
    .with_symbol(Symbol::Journal),
    Named::new(
        "Refresh",
        Group::Workspace,
        Kind::Often,
        ShellCommand::Refresh,
        |shell: &Shell| {
            shell.connection(&Stream::Inbox) == Connection::Live
                || shell.said_too_much().next().is_some()
                || shell.changes_said_too_much()
        },
    )
    .with_symbol(Symbol::Refresh)
    .with_keys("⌘R", &["cmd-r"])
    .in_fields_too(),
    Named::new(
        "New session",
        Group::Workspace,
        Kind::Often,
        ShellCommand::Open(Page::NEW_TAB),
        |shell: &Shell| shell.shows_tabs() && shell.tabs().is_of_a_workspace(),
    )
    .with_symbol(Symbol::New)
    .with_keys("⌘T", &["cmd-t"])
    .in_fields_too(),
    Named::new(
        "Go to a file",
        Group::GoTo,
        Kind::Often,
        ShellCommand::Open(Page::FILES),
        Shell::has_files,
    )
    .with_symbol(Symbol::File)
    .with_keys("⌘P", &["cmd-p"])
    .in_fields_too(),
    Named::new(
        "Go to its session",
        Group::GoTo,
        Kind::Often,
        ShellCommand::Tabs(TabCommand::GoToSession),
        |shell: &Shell| shell.tabs.session().is_some(),
    )
    .with_symbol(Symbol::Session)
    .with_keys("T", &["t"]),
    Named::new(
        "Open in my terminal",
        Group::GoTo,
        Kind::Often,
        ShellCommand::Tabs(TabCommand::OpenInMyTerminal),
        |shell: &Shell| shell.tabs.session().is_some(),
    )
    .with_symbol(Symbol::Session),
    Named::new(
        "Leave the session, to the list",
        Group::GoTo,
        Kind::Moves,
        ShellCommand::Tabs(TabCommand::GoToTheList),
        |_| true,
    )
    .with_keys("⌘L", &["cmd-l"])
    .in_fields_too(),
    // ⇧⌘] is ⌘} to an app, where ⇧ and ] are }.
    Named::new(
        "Next tab",
        Group::Tabs,
        Kind::Moves,
        ShellCommand::Tabs(TabCommand::Next),
        |shell: &Shell| shell.shows_tabs() && shell.tabs.has_several(),
    )
    .with_keys("⇧⌘]", &["cmd-}", "cmd-shift-]"])
    .in_fields_too()
    .repeating(),
    Named::new(
        "Previous tab",
        Group::Tabs,
        Kind::Moves,
        ShellCommand::Tabs(TabCommand::Previous),
        |shell: &Shell| shell.shows_tabs() && shell.tabs.has_several(),
    )
    .with_keys("⇧⌘[", &["cmd-{", "cmd-shift-["])
    .in_fields_too()
    .repeating(),
    Named::new(
        "Close the tab",
        Group::Tabs,
        Kind::Acts,
        ShellCommand::Tabs(TabCommand::CloseFront),
        // With a session that komrade started, the palette has "End the session…".
        |shell: &Shell| shell.shows_tabs() && shell.only_closes_the_front(),
    )
    .with_keys("⌘W", &["cmd-w"])
    .in_fields_too(),
    Named::new(
        "Split: a new shell on the right",
        Group::Tabs,
        Kind::Acts,
        ShellCommand::Tabs(TabCommand::StartShellBeside),
        |shell: &Shell| shell.shows_tabs() && shell.tabs().can_start_a_session,
    )
    .with_symbol(Symbol::Pane)
    .with_keys("⌘D", &["cmd-d"])
    .in_fields_too(),
    // ⇧⌘ and an arrow selects text in a field.
    moves(
        "Split: move the tab left",
        Way::Left,
        "⇧⌘←",
        &["cmd-shift-left"],
        |shell| shell.shows_tabs() && shell.tabs.can_move(Way::Left),
    ),
    moves(
        "Split: move the tab right",
        Way::Right,
        "⇧⌘→",
        &["cmd-shift-right"],
        |shell| shell.shows_tabs() && shell.tabs.can_move(Way::Right),
    ),
    moves(
        "Split: move the tab up",
        Way::Up,
        "⇧⌘↑",
        &["cmd-shift-up"],
        |shell| shell.shows_tabs() && shell.tabs.can_move(Way::Up),
    ),
    moves(
        "Split: move the tab down",
        Way::Down,
        "⇧⌘↓",
        &["cmd-shift-down"],
        |shell| shell.shows_tabs() && shell.tabs.can_move(Way::Down),
    ),
    goes(
        "Go to the pane on the left",
        Way::Left,
        "⌥⌘←",
        &["alt-cmd-left"],
        |shell| shell.shows_tabs() && shell.tabs.can_go(Way::Left),
    ),
    goes(
        "Go to the pane on the right",
        Way::Right,
        "⌥⌘→",
        &["alt-cmd-right"],
        |shell| shell.shows_tabs() && shell.tabs.can_go(Way::Right),
    ),
    goes(
        "Go to the pane above",
        Way::Up,
        "⌥⌘↑",
        &["alt-cmd-up"],
        |shell| shell.shows_tabs() && shell.tabs.can_go(Way::Up),
    ),
    goes(
        "Go to the pane below",
        Way::Down,
        "⌥⌘↓",
        &["alt-cmd-down"],
        |shell| shell.shows_tabs() && shell.tabs.can_go(Way::Down),
    ),
    Named::new(
        "End the session…",
        Group::Tabs,
        Kind::Acts,
        ShellCommand::AskToEnd,
        |shell: &Shell| shell.shows_tabs() && matches!(shell.tabs.front(), Some(Tab::Session(_))),
    )
    .with_symbol(Symbol::Stop),
    Named::new(
        "Open Changes",
        Group::Changes,
        Kind::Often,
        ShellCommand::Tabs(TabCommand::GoTo(Tab::Changes)),
        |shell: &Shell| shell.tabs.has_changes(),
    )
    .with_symbol(Symbol::File)
    .with_keys("⇧⌘D", &["cmd-shift-d"])
    .in_fields_too(),
    Named::new(
        "Hide or show the list",
        Group::Window,
        Kind::Acts,
        ShellCommand::ToggleList,
        |_| true,
    )
    .with_symbol(Symbol::Sidebar)
    .with_keys("\\", &["\\"]),
    Named::new(
        "Display options",
        Group::Window,
        Kind::Often,
        ShellCommand::Open(Page::DISPLAY_OPTIONS),
        |_| true,
    )
    .with_symbol(Symbol::Options),
    Named::new(
        "Every key",
        Group::Window,
        Kind::Acts,
        ShellCommand::ToggleKeys,
        |_| true,
    )
    .with_keys("?", &["?", "shift-/"]),
];

/// Moves the tab in front that way. The list of every key has one line for the four of them.
const fn moves(
    name: &'static str,
    way: Way,
    caps: &'static str,
    keys: &'static [&'static str],
    when: fn(&Shell) -> bool,
) -> Named<ShellCommand, Shell> {
    let command = ShellCommand::Tabs(TabCommand::Move(way));
    Named::new(name, Group::Tabs, Kind::Acts, command, when)
        .with_symbol(Symbol::Pane)
        .with_keys(caps, keys)
        .sharing_a_line()
}

/// Goes to the pane that way, with one line for the four of them too.
const fn goes(
    name: &'static str,
    way: Way,
    caps: &'static str,
    keys: &'static [&'static str],
    when: fn(&Shell) -> bool,
) -> Named<ShellCommand, Shell> {
    let command = ShellCommand::Tabs(TabCommand::Go(way));
    Named::new(name, Group::Tabs, Kind::Moves, command, when)
        .with_symbol(Symbol::Pane)
        .with_keys(caps, keys)
        .in_fields_too()
        .repeating()
        .sharing_a_line()
}

/// The keys that go to a tab by its place, as one line of the list of every key.
pub const TABS_BY_PLACE: KeyLine = KeyLine {
    group: Group::Tabs,
    name: "Tab 1 to 9",
    caps: "⌘1–9",
};

/// The keys that move a tab to a pane and that go to one, each as one line of the list of every key.
pub const PANES_BY_ARROW: [KeyLine; 2] = [
    KeyLine {
        group: Group::Tabs,
        name: "Split: move the tab that way",
        caps: "⇧⌘ arrow",
    },
    KeyLine {
        group: Group::Tabs,
        name: "Go to the pane that way",
        caps: "⌥⌘ arrow",
    },
];

/// The place of the tab that `key` goes to.
fn place_of_the_tab(key: &str) -> Option<usize> {
    let place = key.strip_prefix("cmd-")?.parse().ok()?;
    (1..=9).contains(&place).then_some(place)
}

/// How long after the first of two keys the second one counts as pressed after it.
pub const NEXT_KEY_WITHIN: chrono::TimeDelta = chrono::TimeDelta::milliseconds(1200);

/// How long after the last key of a line that I type in a session the next one still belongs to it.
pub const TYPES_ON_WITHIN: chrono::TimeDelta = chrono::TimeDelta::seconds(1);

/// How long a key does nothing after a dialog closed or a question came by itself.
const KEYS_REST_FOR: chrono::TimeDelta = chrono::TimeDelta::milliseconds(500);

/// How long a refresh shows as asking when the sources say nothing.
/// A forge that fails as it failed before changes nothing on the stream, so the window cannot tell it answered.
pub const REFRESH_SHOWN_FOR: chrono::TimeDelta = chrono::TimeDelta::seconds(15);

/// How long a refresh that asks no forge shows as asking: long enough to read, since nothing is waited for.
pub const REFRESH_WITHOUT_FORGE_SHOWN_FOR: chrono::TimeDelta =
    chrono::TimeDelta::milliseconds(1600);

/// How long the window tells that something is done which happened outside it.
pub const TOLD_FOR: chrono::TimeDelta = chrono::TimeDelta::milliseconds(1600);

/// How long the main area waits for the layouts of the workspaces before it says so.
pub const LOADS_QUIETLY_FOR: chrono::TimeDelta = chrono::TimeDelta::milliseconds(300);

/// What reaches the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellInput {
    /// The window is on the screen.
    WindowOpened,
    /// The window came to the front.
    WindowActivated,
    /// Something I did, by a key or a click.
    Command(ShellCommand),
    /// Say this in a toast.
    Say(Toast),
    /// What was said about this is over: take its toast away.
    Unsay(ToastSubject),
    /// The moment came that [`Shell::wakes_at`] named.
    TimePassed,
    /// The refresh that I just asked for asks no forge, so it shows for [`REFRESH_WITHOUT_FORGE_SHOWN_FOR`] at most.
    RefreshAsksNoForge,
    /// The sources that a refresh asks said how current they are: one that I asked for is answered.
    RefreshAnswered,
    /// A stream brought a message.
    Heard(Stream),
    /// A stream did not open. The app tries again, and says so each time.
    Refused { stream: Stream, refusal: Refusal },
    /// A stream ended after it was open.
    Ended(Stream),
    /// The keys went to `focus`.
    Focused(Focus),
    /// The field in the main area that had the keys is gone. They go to what is there, unless they are elsewhere by now.
    FieldLeft,
    /// I went to a line of the list, which takes the keys out of the main area.
    WentToTheList,
    /// The main area is this large now.
    Resized(Room),
    /// The main area is about `open` from now on, or about nothing, and each session is at the row that `sessions_at`
    /// says: the selection came to another tile, or a workspace has other sessions.
    Opened {
        open: Option<OpenWorkspace>,
        sessions_at: BTreeMap<SessionId, RowId>,
    },
    /// The stream of the layouts brought this. It says itself that the stream was heard.
    Layouts(LayoutMessage),
    /// What came of [`TabsEvent::LayoutAsked`].
    LayoutAnswered {
        workspace: WorkspaceAddress,
        answer: LayoutAnswer,
    },
    /// What came of [`TabsEvent::StartAsked`].
    StartAnswered {
        start: SessionStart,
        answer: StartAnswer,
    },
    /// This session started because I asked a feature for it. It comes to the front with the keys once the open
    /// workspace has it, unless I go elsewhere or type before.
    SessionComes(SessionId),
    /// I typed, in the session in front or in a field. One that I started before does not come to the front any more: it
    /// would get the rest of what I type.
    Typed(TypedIn),
    /// I did something else than typing, so the line that I typed in a session is over.
    DidSomethingElse,
    /// The answer to [`TabsEvent::CloseAsked`].
    Closes {
        session: SessionName,
        ends: EndsWithIt,
    },
    /// What came of [`TabsEvent::EndAsked`]: it ended, or why it did not.
    EndAnswered {
        session: SessionName,
        answer: Result<(), Failure>,
    },
    /// What came of [`TabsEvent::TerminalAsked`]: my terminal shows it, or why it does not.
    TerminalAnswered {
        session: SessionName,
        answer: Result<(), Failure>,
    },
    /// A feature opened its dialog, which has the keys until it closes.
    DialogOpened,
    /// The dialog closed.
    DialogClosed,
    /// The dialog closed, and not by anything that I did.
    DialogClosedByItself,
    /// The list of the factories has nothing more to do: I chose one, or there is no switch any more.
    FactoriesClosed,
    /// Open the palette on `page`, with `query` typed in it.
    Open { page: Page, query: String },
    /// The window looks at these changes now, or at none: the selection came to a workspace that names them, or left it.
    Looked(Vec<ChangeRef>),
    /// This head counts as unread from now on. The inbox and the changes I look at are followed again with it.
    Counted(UnreadCounts),
}

/// What the app does for the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellEffect {
    /// Open a live stream, and try until it opens.
    /// Each try that fails comes back as [`ShellInput::Refused`], and each message as [`ShellInput::Heard`].
    Follow(Stream),
    /// Follow the journal no more: nobody looks at it.
    LetGoOfTheJournal,
    /// Ask whoever serves a stream to ask its own sources now.
    Refresh(Stream),
    /// Follow the stream of each of these changes, and of no other. One that is open already stays open.
    /// Following is how the daemon learns what the window looks at, and no operation says it.
    /// A message of one comes back as [`ShellInput::Heard`] of its [`Stream::Change`].
    LookAt(Vec<ChangeRef>),
    /// Put `text` on the clipboard.
    Copy { text: String },
    /// Go to what a toast about this says. Whoever said it knows where that is.
    ShowWhatIsSaid(ToastSubject),
    /// I took the toast about this away.
    Dismissed(ToastSubject),
    /// Tell the features whose views the tabs show.
    Tell(TabsEvent),
    /// Another screen came to the front.
    CameToTheFront(Screen),
}

/// How one stream stands, and when it was last known to be live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Followed {
    connection: Connection,
    live_at: Option<Timestamp>,
}

impl Followed {
    /// It ended at `now`. Until then it was live, also while it had nothing to say.
    fn ended(&mut self, now: Timestamp) {
        if self.connection == Connection::Live {
            self.live_at = Some(now);
        }
        self.connection = Connection::Connecting;
    }
}

/// A change that the window looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LookedAt {
    change: ChangeRef,
    stream: Followed,
    asking: Asking,
}

impl LookedAt {
    /// The daemon is asked for `change`, and said nothing yet.
    fn opening(change: ChangeRef) -> Self {
        Self {
            change,
            stream: OPENING,
            asking: Asking::Out,
        }
    }

    /// Whether the daemon said last that it does not know it, and is not asked again.
    fn stays_not_known(&self) -> bool {
        self.stream.connection == Connection::NotKnown && self.asking == Asking::Answered
    }

    fn said_too_much(&self) -> bool {
        self.stream.connection == Connection::TooLarge
    }
}

/// How asking for a change stands, which the daemon answers with its stream or a refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asking {
    /// It has no answer yet.
    Out,
    /// It has no answer yet, and the inbox said something since it was asked.
    Overtaken,
    Answered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellConfig {
    /// For how long after I close a tab "nothing runs there" is believed, and the session ends without a question.
    /// Something may have started since in an answer that comes later.
    pub nothing_runs_holds_for: chrono::TimeDelta,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            nothing_runs_holds_for: chrono::TimeDelta::seconds(1),
        }
    }
}

/// The state of one window that no feature owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    front: Screen,
    /// Where the keys were before the place that is in front.
    before_the_place: Area,
    /// The screens that the place in front is over, the last one right under it. Empty while there is no place in front.
    came_from: Vec<Screen>,
    focus: Focus,
    /// What is open over the window.
    over: Over,
    /// Where the keys go back to when that closes.
    beneath: Focus,
    list: Panel,
    tabs: AllTabs,
    config: ShellConfig,
    /// The key I pressed last, while it waits for the one after it.
    first_key: Option<FirstKey>,
    /// When the last key came of the line that I type in a session, while I did nothing else since.
    line_typed_at: Option<Timestamp>,
    keys_rest: Option<KeysRest>,
    inbox: Followed,
    sessions: Followed,
    fleet: Followed,
    layouts: Followed,
    mail: Followed,
    questions: Followed,
    journal: Followed,
    looking: Vec<LookedAt>,
    /// The head that the streams are followed with.
    counting: UnreadCounts,
    /// Until when a refresh that I asked for shows as asking, while the sources did not answer it.
    refresh_shown_until: Option<Timestamp>,
    toasts: Toasts,
    /// What the window tells for a moment, and until when.
    told: Option<(String, Timestamp)>,
    /// Since when the main area waits for the layout of the open workspace.
    loading: Option<(Timestamp, Loading)>,
}

/// A key does nothing until then: I may have pressed it for what was there before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KeysRest {
    until: Timestamp,
    after: CameByItself,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CameByItself {
    /// A dialog closed.
    Close,
    /// A question came whose answer ends a session, so each key in the rest makes it longer.
    Question,
}

/// The first of two keys that are pressed one after the other.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FirstKey {
    key: String,
    at: Timestamp,
}

/// A stream that is being opened, and brought nothing yet.
const OPENING: Followed = Followed {
    connection: Connection::Connecting,
    live_at: None,
};

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

impl Shell {
    /// A window whose streams are not open, with its keys in the window.
    pub fn new() -> Self {
        Self {
            front: Screen::default(),
            before_the_place: Area::List,
            came_from: Vec::new(),
            focus: Focus::Commands,
            over: Over::Nothing,
            beneath: Focus::Commands,
            list: Panel::Shown,
            tabs: AllTabs::default(),
            config: ShellConfig::default(),
            first_key: None,
            line_typed_at: None,
            keys_rest: None,
            inbox: OPENING,
            sessions: OPENING,
            fleet: OPENING,
            layouts: OPENING,
            mail: OPENING,
            questions: OPENING,
            journal: OPENING,
            looking: Vec::new(),
            counting: UnreadCounts::default(),
            refresh_shown_until: None,
            toasts: Toasts::default(),
            told: None,
            loading: None,
        }
    }

    /// The same, with `config`.
    pub fn with_config(config: ShellConfig) -> Self {
        Self {
            config,
            ..Self::new()
        }
    }

    /// The same, where `fronts` was in front when the window was closed.
    pub fn remembering(mut self, fronts: Vec<InFront>) -> Self {
        self.tabs.remember(fronts);
        self
    }

    /// A window as [`new`](Self::new) is, whose streams are followed with `counting` as the head that counts.
    pub fn counting(counting: UnreadCounts) -> Self {
        Self {
            counting,
            ..Self::new()
        }
    }

    /// Takes in one input at the moment `now`, and returns what the app has to do.
    pub fn handle(&mut self, input: ShellInput, now: Timestamp) -> Vec<ShellEffect> {
        let by = match &input {
            ShellInput::Command(ShellCommand::Tabs(_)) => SelectedBy::Me,
            _ => SelectedBy::Itself,
        };
        let front = self.front;
        let mut effects = self.take(input, now);
        if self.front != front {
            effects.extend(self.follows_the_journal(front));
            self.says_what_is_in_front(by, &mut effects);
        } else if self.front.is_a_place() {
            for effect in &mut effects {
                if let ShellEffect::Tell(event @ TabsEvent::InSight { .. }) = effect {
                    *event = self.tabs.covered();
                }
            }
        }
        self.loading = self.tabs.is_loading().then(|| {
            let since = self.loading.map_or(now, |(since, _)| since);
            let says = match now >= since + LOADS_QUIETLY_FOR {
                true => Loading::Aloud,
                false => Loading::Quietly,
            };
            (since, says)
        });
        effects
    }

    fn take(&mut self, input: ShellInput, now: Timestamp) -> Vec<ShellEffect> {
        self.toasts.pass(now);
        self.refresh_shown_until.take_if(|until| now >= *until);
        self.told.take_if(|(_, until)| now >= *until);
        match input {
            ShellInput::TimePassed => Vec::new(),
            ShellInput::Say(toast) => {
                self.toasts.say(toast, now);
                Vec::new()
            }
            ShellInput::Unsay(about) => {
                self.toasts.unsay(&about);
                Vec::new()
            }
            ShellInput::Command(ShellCommand::Toast { id, command }) => {
                let asks = self.toasts.run(id, command, now);
                let asked = asks.map(|asks| match asks {
                    Asks::Seen(about) => ShellEffect::Dismissed(about),
                    Asks::Copy(text) => ShellEffect::Copy { text },
                    Asks::Show(about) => ShellEffect::ShowWhatIsSaid(about),
                });
                asked.into_iter().collect()
            }
            ShellInput::Command(ShellCommand::Show(screen)) => self.show(screen),
            ShellInput::Command(ShellCommand::GoToOrLeave(screen)) => {
                match self.front == screen && self.area() == Area::Main {
                    true => self.leaves_the_place(),
                    false => self.show(screen),
                }
            }
            ShellInput::Command(ShellCommand::LeavePlace) => self.leaves_the_place(),
            ShellInput::Command(ShellCommand::Tabs(command)) => {
                if command == TabCommand::GoToTheList {
                    if !self.front.has_the_list() {
                        return Vec::new();
                    }
                    self.list = Panel::Shown;
                }
                if self.front.is_a_place() {
                    match command {
                        TabCommand::GoToPlace(_)
                        | TabCommand::Next
                        | TabCommand::Previous
                        | TabCommand::Go(_)
                        | TabCommand::Move(_)
                        | TabCommand::EnterPane(_)
                        | TabCommand::CloseFront
                        | TabCommand::Close(_)
                        | TabCommand::StartShellBeside => return Vec::new(),
                        TabCommand::GoToTheList => {
                            self.put_the_keys(Focus::Commands);
                            return Vec::new();
                        }
                        TabCommand::GoTo(_)
                        | TabCommand::GoToSession
                        | TabCommand::Enter
                        | TabCommand::Start(_) => self.uncovers_the_tabs(),
                        TabCommand::OpenInMyTerminal => {}
                    }
                }
                if command == TabCommand::StartShellBeside && self.tabs.lacks_room_beside() {
                    let says = words::NO_ROOM_FOR_A_PANE.to_owned();
                    self.told = Some((says, now + TOLD_FOR));
                    return Vec::new();
                }
                let done = self.tabs.run(command, now);
                self.tell(done)
            }
            ShellInput::Command(ShellCommand::Drag(command)) => {
                let done = self.tabs.drag(command);
                self.tell(done)
            }
            ShellInput::Opened { open, sessions_at } => {
                let done = self.tabs.open(open, sessions_at);
                self.tell(done)
            }
            ShellInput::Layouts(message) => {
                self.layouts = Followed {
                    connection: Connection::Live,
                    live_at: Some(now),
                };
                match &message {
                    StreamMessage::Snapshot(said) | StreamMessage::Resync(said) => {
                        match &said.state.not_read {
                            Some(reason) => self.toasts.say(words::layouts_not_read(reason), now),
                            None => self.toasts.unsay(&words::layouts()),
                        }
                    }
                    StreamMessage::Change(said) => {
                        if matches!(said.change, LayoutChange::LayoutsRead { .. }) {
                            self.toasts.unsay(&words::layouts());
                        }
                    }
                }
                let done = self.tabs.hear(message);
                self.tell(done)
            }
            ShellInput::LayoutAnswered { workspace, answer } => {
                let (layout, failure) = match answer {
                    LayoutAnswer::Changed(layout) => (Some(layout), None),
                    // Its tab goes by itself.
                    LayoutAnswer::Refused(ChangeLayoutError::SessionEnded { .. }) => (None, None),
                    LayoutAnswer::Refused(error) => {
                        let reason = error.to_string();
                        (None, Some(Failure::NotDone { reason }))
                    }
                    LayoutAnswer::Failed(failure) => (None, Some(failure)),
                };
                if let Some(failure) = failure {
                    let toast = words::not_laid_out(&workspace, failure);
                    self.toasts.say(toast, now);
                }
                let done = self.tabs.layout_answered(&workspace, layout);
                self.tell(done)
            }
            ShellInput::Resized(room) => {
                let done = self.tabs.resize(room);
                self.tell(done)
            }
            ShellInput::WentToTheList => {
                self.tabs.stay_here();
                self.uncovers_the_tabs();
                self.tell((Vec::new(), KeysGo::ToTheList))
            }
            ShellInput::StartAnswered { start, answer } => {
                let session = match answer {
                    StartAnswer::Started(session) => Some(session),
                    StartAnswer::WithoutItsAgent { session, reason } => {
                        self.toasts.say(words::no_agent(&start, &reason), now);
                        Some(session)
                    }
                    // The workspace says itself that one started after all, and not whether an agent did in it.
                    StartAnswer::Failed(Failure::NotKnown { .. })
                        if start.runs == NewSession::Shell
                            && self.tabs.has_another_session_since(start.id) =>
                    {
                        None
                    }
                    StartAnswer::Failed(failure) => {
                        self.toasts.say(words::no_session(&start, failure), now);
                        None
                    }
                };
                let done = self.tabs.start_answered(start.id, session);
                self.tell(done)
            }
            ShellInput::Typed(typed_in) => {
                self.tabs.stay_here();
                self.tabs.drop_what_closes();
                self.line_typed_at = match typed_in {
                    TypedIn::TheSession => Some(now),
                    TypedIn::AField => None,
                };
                Vec::new()
            }
            ShellInput::DidSomethingElse => {
                self.line_typed_at = None;
                Vec::new()
            }
            ShellInput::SessionComes(session) => {
                let done = self.tabs.comes(session);
                self.tell(done)
            }
            ShellInput::Closes { session, ends } => {
                let holds_for = self.config.nothing_runs_holds_for;
                let answer = self.tabs.take_closing(&session.id, now, holds_for);
                match (ends, answer) {
                    (_, None) => Vec::new(),
                    (EndsWithIt::Nothing, Some(Answer::Holds)) => {
                        let done = self.tabs.end_wherever_it_is(session);
                        self.tell(done)
                    }
                    (EndsWithIt::Nothing, Some(Answer::MayBeOld))
                    | (EndsWithIt::AProgram | EndsWithIt::NotKnown, Some(_)) => {
                        self.asks_as_it_closes(session, now)
                    }
                }
            }
            ShellInput::EndAnswered { session, answer } => {
                let Err(failure) = answer else {
                    return Vec::new();
                };
                // One that no workspace has any more did end.
                if self.tabs.has_session(&session.id) {
                    self.toasts.say(words::did_not_end(&session, failure), now);
                }
                let done = self.tabs.did_not_end(&session.id);
                self.tell(done)
            }
            ShellInput::TerminalAnswered { session, answer } => {
                match answer {
                    Ok(()) => {
                        let says = words::opened_in_my_terminal(&session);
                        self.told = Some((says, now + TOLD_FOR));
                    }
                    Err(failure) => {
                        let toast = words::not_in_my_terminal(&session, failure);
                        self.toasts.say(toast, now);
                    }
                }
                Vec::new()
            }
            ShellInput::Command(ShellCommand::OpenNewTabIn(pane)) => {
                // The keys stay in the list when I am in that pane already.
                let effects = match self.tabs.pane() == Some(pane) {
                    true => Vec::new(),
                    false => {
                        let done = self.tabs.run(TabCommand::EnterPane(pane), now);
                        self.tell(done)
                    }
                };
                let page = Palette::on(Page::NEW_TAB, String::new());
                self.open(Over::Palette(page));
                effects
            }
            ShellInput::Command(ShellCommand::OpenSessionMenu { session, at }) => {
                let tab = Tab::Session(session.clone());
                let done = self.tabs.run(TabCommand::GoTo(tab), now);
                let effects = self.tell(done);
                // The one that I pressed may have left just before.
                let front = self.session_in_front().filter(|it| it.id == session);
                if let Some(session) = front {
                    let menu = SessionMenu::of(session, at, self.ways_of_the_menu());
                    self.open(Over::SessionMenu(menu));
                }
                effects
            }
            ShellInput::Command(ShellCommand::AskToEnd) => {
                self.tabs.stay_here();
                let session = self.session_in_front();
                if let Some(session) = session.filter(|_| self.shows_tabs()) {
                    let menu = SessionMenu::asking(session, MenuAt::Button);
                    self.open(Over::SessionMenu(menu));
                }
                Vec::new()
            }
            ShellInput::Command(ShellCommand::Menu(command)) => self.in_the_menu(command, now),
            // It drops from a button of the tabs.
            ShellInput::Command(ShellCommand::Open(page))
                if page == Page::NEW_TAB && !self.shows_tabs() =>
            {
                Vec::new()
            }
            ShellInput::Command(ShellCommand::Open(page))
                if page == Page::FILES && !self.has_files() =>
            {
                Vec::new()
            }
            ShellInput::Command(ShellCommand::Open(page)) => {
                match &self.over {
                    Over::Palette(palette) if *palette.page() == page => self.close(),
                    _ => self.open(Over::Palette(Palette::on(page, String::new()))),
                }
                Vec::new()
            }
            ShellInput::Open { page, query } => {
                self.open(Over::Palette(Palette::on(page, query)));
                Vec::new()
            }
            ShellInput::DialogOpened => {
                self.open(Over::Dialog);
                Vec::new()
            }
            ShellInput::DialogClosed => {
                if self.over == Over::Dialog {
                    self.close();
                }
                Vec::new()
            }
            ShellInput::DialogClosedByItself => {
                if self.over == Over::Dialog {
                    self.close();
                    self.keys_rest = Some(KeysRest {
                        until: now + KEYS_REST_FOR,
                        after: CameByItself::Close,
                    });
                }
                Vec::new()
            }
            ShellInput::Command(ShellCommand::ToggleKeys) => {
                self.toggle(Over::Keys);
                Vec::new()
            }
            ShellInput::Command(ShellCommand::ToggleFactories) => {
                self.toggle(Over::Factories);
                Vec::new()
            }
            ShellInput::FactoriesClosed => {
                if self.over == Over::Factories {
                    self.close();
                }
                Vec::new()
            }
            ShellInput::Command(ShellCommand::ToggleList) => {
                if !self.front.has_the_list() {
                    return Vec::new();
                }
                self.list = match self.list {
                    Panel::Shown => Panel::Hidden,
                    Panel::Hidden => Panel::Shown,
                };
                // The field that they are in is in the list.
                if self.list == Panel::Hidden && self.focus == Focus::Text {
                    self.focus = Focus::Commands;
                }
                // A place has keys of its own, and nothing else is in sight then.
                if self.list == Panel::Hidden
                    && self.front.is_a_place()
                    && self.area() == Area::List
                {
                    self.put_the_keys(Focus::Tab);
                }
                Vec::new()
            }
            ShellInput::WindowOpened => vec![
                ShellEffect::Follow(Stream::Inbox),
                ShellEffect::Follow(Stream::Sessions),
                ShellEffect::Follow(Stream::Fleet),
                ShellEffect::Follow(Stream::Layouts),
                ShellEffect::Follow(Stream::Mail),
                ShellEffect::Follow(Stream::Questions),
            ],
            // I did not ask for this one, so nothing says that it waits.
            ShellInput::WindowActivated => self.refresh(),
            ShellInput::Command(ShellCommand::Refresh) => {
                let mut asked = self.refresh();
                if !asked.is_empty() {
                    self.refresh_shown_until = Some(now + REFRESH_SHOWN_FOR);
                }
                // What was too large may be smaller by now.
                let again: Vec<Stream> = self.said_too_much().collect();
                for stream in again {
                    if let Some(followed) = self.followed_mut(&stream) {
                        followed.ended(now);
                    }
                    asked.push(ShellEffect::Follow(stream));
                }
                if self.changes_said_too_much() {
                    for looked_at in &mut self.looking {
                        if looked_at.said_too_much() {
                            looked_at.stream.ended(now);
                            looked_at.asking = Asking::Out;
                        }
                    }
                    asked.push(self.look());
                }
                asked
            }
            ShellInput::RefreshAsksNoForge => {
                let until = now + REFRESH_WITHOUT_FORGE_SHOWN_FOR;
                self.refresh_shown_until = self.refresh_shown_until.map(|it| it.min(until));
                Vec::new()
            }
            ShellInput::RefreshAnswered => {
                self.refresh_shown_until = None;
                Vec::new()
            }
            ShellInput::Heard(stream) => {
                let was = self.connection(&stream);
                if let Some(followed) = self.followed_mut(&stream) {
                    followed.connection = Connection::Live;
                    followed.live_at = Some(now);
                }
                match stream {
                    Stream::Inbox => match was {
                        Connection::Live => self.inbox_said_more(),
                        Connection::Connecting
                        | Connection::NoDaemon
                        | Connection::NotServed
                        | Connection::NotKnown
                        | Connection::TooLarge => self.inbox_is_back(),
                    },
                    Stream::Change(change) => {
                        if let Some(looked_at) = self.looked_at_mut(&change) {
                            looked_at.asking = Asking::Answered;
                        }
                        Vec::new()
                    }
                    Stream::Sessions
                    | Stream::Fleet
                    | Stream::Layouts
                    | Stream::Mail
                    | Stream::Questions
                    | Stream::Journal => Vec::new(),
                }
            }
            ShellInput::Refused { stream, refusal } => {
                if stream == Stream::Inbox {
                    self.refresh_shown_until = None;
                }
                if let Some(followed) = self.followed_mut(&stream) {
                    followed.connection = match refusal {
                        Refusal::Unreachable => Connection::NoDaemon,
                        Refusal::NotServed => Connection::NotServed,
                        Refusal::NotKnown => Connection::NotKnown,
                        Refusal::Closed => Connection::Connecting,
                        Refusal::TooLarge => Connection::TooLarge,
                    };
                }
                if stream == Stream::Layouts && refusal != Refusal::Unreachable {
                    let done = self.tabs.has_its_own();
                    return self.tell(done);
                }
                let answers = match refusal {
                    Refusal::NotKnown | Refusal::NotServed | Refusal::TooLarge => true,
                    // It is tried again.
                    Refusal::Unreachable | Refusal::Closed => false,
                };
                if let Stream::Change(change) = &stream
                    && answers
                    && let Some(looked_at) = self.looked_at_mut(change)
                {
                    let asking = std::mem::replace(&mut looked_at.asking, Asking::Answered);
                    if asking == Asking::Overtaken && looked_at.stays_not_known() {
                        return vec![self.look()];
                    }
                }
                Vec::new()
            }
            ShellInput::Ended(Stream::Inbox) => {
                self.refresh_shown_until = None;
                self.inbox.ended(now);
                vec![ShellEffect::Follow(Stream::Inbox)]
            }
            ShellInput::Ended(Stream::Sessions) => {
                self.sessions.ended(now);
                vec![ShellEffect::Follow(Stream::Sessions)]
            }
            ShellInput::Ended(Stream::Fleet) => {
                self.fleet.ended(now);
                vec![ShellEffect::Follow(Stream::Fleet)]
            }
            ShellInput::Ended(Stream::Layouts) => {
                self.layouts.ended(now);
                vec![ShellEffect::Follow(Stream::Layouts)]
            }
            ShellInput::Ended(Stream::Mail) => {
                self.mail.ended(now);
                vec![ShellEffect::Follow(Stream::Mail)]
            }
            ShellInput::Ended(Stream::Questions) => {
                self.questions.ended(now);
                vec![ShellEffect::Follow(Stream::Questions)]
            }
            ShellInput::Ended(Stream::Journal) => match self.front {
                Screen::Journal => {
                    self.journal.ended(now);
                    vec![ShellEffect::Follow(Stream::Journal)]
                }
                Screen::Workspace | Screen::WalkieTalkie | Screen::Questions | Screen::Briefing => {
                    Vec::new()
                }
            },
            ShellInput::Ended(Stream::Change(change)) => {
                // A stream that ended while the window looks at its change is opened again.
                // One that ended because the window looks elsewhere is the one of another change.
                let Some(looked_at) = self.looked_at_mut(&change) else {
                    return Vec::new();
                };
                looked_at.stream.ended(now);
                looked_at.asking = Asking::Out;
                vec![self.look()]
            }
            ShellInput::Focused(focus) => {
                // The field that they go to is in the list.
                if focus == Focus::Text {
                    if !self.front.has_the_list() {
                        self.uncovers_the_tabs();
                    }
                    self.list = Panel::Shown;
                }
                if matches!(focus, Focus::Text | Focus::TextInPlace) {
                    self.tabs.stay_here();
                }
                self.put_the_keys(focus);
                Vec::new()
            }
            ShellInput::FieldLeft => {
                let is_there = match self.over {
                    Over::Nothing => self.focus,
                    Over::Palette(_)
                    | Over::SessionMenu(_)
                    | Over::Keys
                    | Over::Factories
                    | Over::Dialog => self.beneath,
                };
                if is_there == Focus::TextInPlace {
                    self.put_the_keys(self.focus_of_the_tab());
                }
                Vec::new()
            }
            ShellInput::Looked(changes) => {
                if changes == self.changes_looked_at() {
                    return Vec::new();
                }
                let stands = |change: ChangeRef| {
                    let looked_at = self.looking.iter().find(|it| it.change == change);
                    looked_at.cloned().unwrap_or(LookedAt::opening(change))
                };
                self.looking = changes.into_iter().map(stands).collect();
                vec![self.look()]
            }
            ShellInput::Counted(counting) => {
                if counting == self.counting {
                    return Vec::new();
                }
                // Following the other head is following another stream, which starts with a snapshot.
                self.counting = counting;
                self.inbox.ended(now);
                let mut effects = vec![ShellEffect::Follow(Stream::Inbox)];
                if !self.looking.is_empty() {
                    for looked_at in &mut self.looking {
                        *looked_at = LookedAt::opening(looked_at.change.clone());
                    }
                    effects.push(self.look());
                }
                effects
            }
        }
    }

    /// Puts the keys at `focus`. What is open over the window keeps them until it closes.
    fn put_the_keys(&mut self, focus: Focus) {
        match self.over {
            Over::Nothing => self.focus = focus,
            Over::Palette(_)
            | Over::SessionMenu(_)
            | Over::Keys
            | Over::Factories
            | Over::Dialog => self.beneath = focus,
        }
    }

    fn shows_tabs(&self) -> bool {
        !self.front.is_a_place()
    }

    /// Whether there is something open whose files I can go to.
    fn has_files(&self) -> bool {
        self.shows_tabs() && self.tabs.view().open.is_some()
    }

    fn uncovers_the_tabs(&mut self) {
        self.front = Screen::Workspace;
        self.came_from.clear();
    }

    fn leaves_the_place(&mut self) -> Vec<ShellEffect> {
        let under = self.came_from.pop();
        self.brings_to_the_front(under.unwrap_or_default(), Goes::Back)
    }

    fn show(&mut self, screen: Screen) -> Vec<ShellEffect> {
        self.brings_to_the_front(screen, Goes::On)
    }

    fn brings_to_the_front(&mut self, screen: Screen, goes: Goes) -> Vec<ShellEffect> {
        let before = self.area();
        if screen == self.front {
            if screen.is_a_place() && before == Area::List {
                self.put_the_keys(Focus::Tab);
                return vec![ShellEffect::Tell(TabsEvent::KeysTaken)];
            }
            return Vec::new();
        }
        let from = std::mem::replace(&mut self.front, screen);
        if screen.is_a_place() {
            // A session that I started before does not take the keys from the place.
            self.tabs.stay_here();
            // Each is behind the one in front once at most, so going back comes to an end.
            self.came_from.retain(|it| *it != screen);
            match goes {
                // The Briefing has one of the questions, so from those nothing goes back into it.
                Goes::On if (from, screen) == (Screen::Briefing, Screen::Questions) => {}
                Goes::On => self.came_from.push(from),
                Goes::Back => {}
            }
            if !from.is_a_place() {
                self.before_the_place = before;
            }
            self.put_the_keys(Focus::Tab);
        } else {
            self.came_from.clear();
            self.put_the_keys(match self.before_the_place {
                Area::List => Focus::Commands,
                Area::Main => self.focus_of_the_tab(),
            });
        }
        let is_taken = before == Area::List && self.area() == Area::Main;
        let taken = is_taken.then_some(ShellEffect::Tell(TabsEvent::KeysTaken));
        taken.into_iter().collect()
    }

    /// Opens the stream of the journal as its place comes to the front, where `before` was, and lets go of it as that leaves.
    fn follows_the_journal(&mut self, before: Screen) -> Option<ShellEffect> {
        let effect = match (self.front, before) {
            (Screen::Journal, _) => ShellEffect::Follow(Stream::Journal),
            (_, Screen::Journal) => ShellEffect::LetGoOfTheJournal,
            (
                Screen::Workspace | Screen::WalkieTalkie | Screen::Questions | Screen::Briefing,
                Screen::Workspace | Screen::WalkieTalkie | Screen::Questions | Screen::Briefing,
            ) => return None,
        };
        // Nothing of it is held while nobody looks, so it is as old as nothing.
        self.journal = OPENING;
        Some(effect)
    }

    /// Says which screen is in front, and which tabs are in sight with it, before anything else that `effects` say.
    fn says_what_is_in_front(&self, by: SelectedBy, effects: &mut Vec<ShellEffect>) {
        effects.retain(|it| !matches!(it, ShellEffect::Tell(TabsEvent::InSight { .. })));
        let in_sight = match self.front.is_a_place() {
            true => self.tabs.covered(),
            false => self.tabs.uncovered(by),
        };
        let first = [
            ShellEffect::CameToTheFront(self.front),
            ShellEffect::Tell(in_sight),
        ];
        effects.splice(0..0, first);
    }

    fn focus_of_the_tab(&self) -> Focus {
        match self.tabs.front() {
            Some(Tab::Session(_)) => Focus::Session,
            Some(Tab::Changes) | None => Focus::Tab,
        }
    }

    /// Moves the keys as the tabs say, and hands on what they tell the features.
    fn tell(&mut self, (events, keys): (Vec<TabsEvent>, KeysGo)) -> Vec<ShellEffect> {
        let before = self.area();
        let mut events = events;
        // Tabs that come and go behind a place leave the keys where they are.
        let keys = match self.shows_tabs() {
            true => keys,
            false => {
                if keys == KeysGo::ToTheList {
                    self.before_the_place = Area::List;
                }
                KeysGo::Nowhere
            }
        };
        match (keys, before) {
            (KeysGo::ToTheTab, _) => {
                self.put_the_keys(self.focus_of_the_tab());
                if before == Area::List {
                    events.push(TabsEvent::KeysTaken);
                }
            }
            (KeysGo::ToTheList, Area::Main) => self.put_the_keys(Focus::Commands),
            (KeysGo::ToTheList, Area::List) | (KeysGo::Nowhere, _) => {}
        }
        if let Over::SessionMenu(menu) = &self.over {
            let is_in_front =
                matches!(self.tabs.front(), Some(Tab::Session(id)) if id == menu.session());
            if !is_in_front {
                self.close();
            }
        }
        events.into_iter().map(ShellEffect::Tell).collect()
    }

    /// Where the menu of the session in front offers to move its tab: to the right, also into a new pane, and to each
    /// pane that there is.
    fn ways_of_the_menu(&self) -> Vec<Way> {
        let is_offered = |way: &Way| match way {
            Way::Right => self.tabs.can_move(*way),
            Way::Left | Way::Up | Way::Down => self.tabs.can_go(*way),
        };
        let ways = [Way::Right, Way::Left, Way::Up, Way::Down];
        ways.into_iter().filter(is_offered).collect()
    }

    /// Asks whether `session` ends, whose tab I closed, unless I went on to something else since.
    fn asks_as_it_closes(&mut self, session: SessionName, now: Timestamp) -> Vec<ShellEffect> {
        let is_here = self.tabs.named(&session.id).is_some();
        if !is_here || !self.shows_tabs() || self.over != Over::Nothing {
            return Vec::new();
        }
        let tab = Tab::Session(session.id.clone());
        let effects = match self.tabs.front() == Some(&tab) {
            true => Vec::new(),
            false => {
                let done = self.tabs.run(TabCommand::GoTo(tab), now);
                self.tell(done)
            }
        };
        let menu = SessionMenu::asking(session, MenuAt::Button);
        self.open(Over::SessionMenu(menu));
        // The question comes by itself, and enter may have been for the session.
        self.keys_rest = Some(KeysRest {
            until: now + KEYS_REST_FOR,
            after: CameByItself::Question,
        });
        effects
    }

    /// Whether closing the tab in front ends nothing.
    fn only_closes_the_front(&self) -> bool {
        match self.tabs.front() {
            None => false,
            Some(Tab::Changes) => true,
            Some(Tab::Session(id)) => match self.tabs.named(id).map(|it| it.started_by) {
                Some(StartedBy::Komrade) => false,
                Some(StartedBy::NotKnown) | None => true,
            },
        }
    }

    fn session_in_front(&self) -> Option<SessionName> {
        match self.tabs.front()? {
            Tab::Session(id) => self.tabs.named(id),
            Tab::Changes => None,
        }
    }

    /// Does `command` in the menu of the session in front.
    fn in_the_menu(&mut self, command: MenuCommand, now: Timestamp) -> Vec<ShellEffect> {
        let Over::SessionMenu(menu) = &mut self.over else {
            return Vec::new();
        };
        let line = match menu.run(command) {
            Chosen::Nothing => return Vec::new(),
            Chosen::Closes => {
                self.close();
                return Vec::new();
            }
            Chosen::Line(line) => line,
        };
        let session = menu.session().clone();
        self.close();
        let done = match line {
            MenuLine::OpenInMyTerminal => self.tabs.run(TabCommand::OpenInMyTerminal, now),
            MenuLine::MoveTheTab(way) => self.tabs.run(TabCommand::Move(way), now),
            MenuLine::CloseTheTab => self.tabs.run(TabCommand::CloseFront, now),
            MenuLine::End => self.tabs.end(&session),
            MenuLine::AskToEnd | MenuLine::KeepRunning => return Vec::new(),
        };
        self.tell(done)
    }

    /// The menu of the session in front, while it is open.
    pub fn session_menu(&self) -> Option<SessionMenuView> {
        match &self.over {
            Over::SessionMenu(menu) => Some(menu.view()),
            _ => None,
        }
    }

    /// What the "+" offers that is no feature's.
    pub fn new_tab_offers(&self) -> Vec<Offer<ShellCommand>> {
        new_tab::offers(&self.tabs())
    }

    /// What the window tells at `now` of something that is done and happened outside it.
    pub fn told(&self, now: Timestamp) -> Option<&str> {
        let told = self.told.as_ref().filter(|(_, until)| now < *until);
        told.map(|(says, _)| says.as_str())
    }

    /// Opens `over`, which takes the keys. When something is open already, it takes its place.
    fn open(&mut self, over: Over) {
        if self.over == Over::Nothing {
            self.beneath = self.focus;
        }
        self.over = over;
        self.focus = Focus::Menu;
    }

    /// Closes `over` when it is open, and opens it otherwise.
    fn toggle(&mut self, over: Over) {
        if self.over == over {
            self.close();
        } else {
            self.open(over);
        }
    }

    /// Closes what is open, and gives the keys back to where they were.
    fn close(&mut self) {
        if self.over != Over::Nothing {
            self.over = Over::Nothing;
            self.focus = self.beneath;
        }
    }

    /// What the window shows of the palette over `offers`, everything that its page has now. A page with nothing left
    /// in it closes. The files are only those that have the words I typed, so that none is left closes nothing.
    pub fn palette_over<C>(&mut self, offers: Vec<Offer<C>>) -> Option<PaletteView<C>> {
        let has_files = self.has_files();
        let Over::Palette(palette) = &mut self.over else {
            return None;
        };
        if offers.is_empty() && !(has_files && *palette.page() == Page::FILES) {
            self.close();
            return None;
        }
        Some(palette.over(offers))
    }

    /// Does `command` in the palette, while the window shows `shown` of it. Returns the command of the line that I
    /// chose, which the app runs once the palette is closed, when that line closes it.
    pub fn in_the_palette<C: Clone>(
        &mut self,
        command: PaletteCommand,
        shown: &PaletteView<C>,
    ) -> Option<C> {
        let Over::Palette(palette) = &mut self.over else {
            return None;
        };
        match palette.run(command, shown) {
            Done::Stays => None,
            Done::Closes => {
                self.close();
                None
            }
            Done::Chose { command, then } => {
                if then == Then::Closes {
                    self.close();
                }
                Some(command)
            }
        }
    }

    /// What is open over the window.
    pub fn over(&self) -> &Over {
        &self.over
    }

    /// Whether a menu of macOS may run `command` now: it can be done, and nothing that is open over the window has the
    /// keys.
    pub fn offers_in_a_menu(&self, command: &ShellCommand) -> bool {
        let mut commands = COMMANDS.iter();
        self.over == Over::Nothing
            && commands.any(|named| named.command == *command && (named.when)(self))
    }

    /// Whether the list at the left is drawn.
    pub fn list(&self) -> Panel {
        self.list
    }

    /// Takes `key`, which I press or hold at `now`, for the line that I was typing when its session lost the keys by itself,
    /// and says whether it belongs to that. It runs no command then, and the line goes on with it.
    pub fn types_on(&mut self, key: &str, now: Timestamp) -> bool {
        let is_a_chord = key.split('-').any(|it| it == "cmd");
        let follows = |last: Timestamp| now - last <= TYPES_ON_WITHIN;
        let is_a_command = match self.focus {
            Focus::Commands | Focus::Tab => true,
            Focus::Session | Focus::Text | Focus::TextInPlace | Focus::Menu => false,
        };
        let types_on = is_a_command && !is_a_chord && self.line_typed_at.is_some_and(follows);
        if types_on {
            self.line_typed_at = Some(now);
        }
        types_on
    }

    /// Whether a key that I press or hold at `now` does nothing, wherever the keys are.
    pub fn keys_rest(&mut self, now: Timestamp) -> bool {
        let Some(rest) = self.keys_rest.as_mut().filter(|it| now < it.until) else {
            return false;
        };
        match rest.after {
            CameByItself::Close => {}
            // The next key belongs to this one, as in a line that I type on.
            CameByItself::Question => rest.until = now + TYPES_ON_WITHIN,
        }
        true
    }

    /// The key that waits for the one I press at `now`. It waits no longer.
    pub fn first_key(&mut self, now: Timestamp) -> Option<String> {
        let first = self.first_key.take()?;
        (now - first.at <= NEXT_KEY_WITHIN).then_some(first.key)
    }

    /// `key`, which I pressed at `now`, waits for the one after it.
    pub fn wait_after(&mut self, key: &str, now: Timestamp) {
        self.first_key = Some(FirstKey {
            key: key.to_owned(),
            at: now,
        });
    }

    /// The streams that said more at once than the app takes, but [those of the changes](Self::changes_said_too_much),
    /// which are asked for together.
    fn said_too_much(&self) -> impl Iterator<Item = Stream> {
        let streams = [
            Stream::Inbox,
            Stream::Sessions,
            Stream::Fleet,
            Stream::Layouts,
            Stream::Mail,
            Stream::Questions,
            Stream::Journal,
        ];
        let is_too_large = |it: &Stream| self.connection(it) == Connection::TooLarge;
        streams.into_iter().filter(is_too_large)
    }

    /// Whether a change that the window looks at said more at once than the app takes.
    fn changes_said_too_much(&self) -> bool {
        self.looking.iter().any(LookedAt::said_too_much)
    }

    /// Asks review to refresh while the inbox is live.
    fn refresh(&self) -> Vec<ShellEffect> {
        match self.inbox.connection {
            Connection::Live => vec![ShellEffect::Refresh(Stream::Inbox)],
            // A stream that opens makes its daemon ask by itself.
            Connection::Connecting
            | Connection::NoDaemon
            | Connection::NotServed
            | Connection::NotKnown
            | Connection::TooLarge => Vec::new(),
        }
    }

    /// Whether a refresh that I asked for is still waiting for the sources at `now`.
    /// One shows as asking for [`REFRESH_SHOWN_FOR`] at most, and for [`REFRESH_WITHOUT_FORGE_SHOWN_FOR`] when it asks
    /// no forge.
    pub fn refreshing(&self, now: Timestamp) -> Refreshing {
        match self.refresh_shown_until {
            Some(until) if now < until => Refreshing::Asking,
            Some(_) | None => Refreshing::Idle,
        }
    }

    /// The toasts in sight, the newest last.
    pub fn toasts(&self) -> &[ShownToast] {
        self.toasts.in_sight()
    }

    /// When the shell has to be told that [time passed](ShellInput::TimePassed), if it has to.
    pub fn wakes_at(&self) -> Option<Timestamp> {
        let toast = self.toasts.next_goes_at();
        let told = self.told.as_ref().map(|(_, until)| *until);
        let wakes = toast.into_iter().chain(self.refresh_shown_until);
        let loads = match self.loading {
            Some((since, Loading::Quietly)) => Some(since + LOADS_QUIETLY_FOR),
            Some(_) | None => None,
        };
        wakes.chain(told).chain(loads).min()
    }

    /// What `key` does with the toasts when nothing else wants it: `escape` dismisses the newest, while the keys are
    /// in the window.
    pub fn dismissed_by(&self, key: &str) -> Option<ShellCommand> {
        let newest = self.toasts.in_sight().last()?;
        let is_a_command = matches!(self.focus, Focus::Commands | Focus::Tab);
        (key == "escape" && is_a_command).then_some(ShellCommand::Toast {
            id: newest.id,
            command: ToastCommand::Dismiss,
        })
    }

    /// Whether I went from `screen` to the place in front, and come back to it.
    pub fn is_behind(&self, screen: Screen) -> bool {
        self.came_from.contains(&screen)
    }

    /// Where I go back to from the place in front.
    pub fn behind(&self) -> Screen {
        self.came_from.last().copied().unwrap_or_default()
    }

    /// What `key` does with the place in front when nothing else wants it: `escape` goes back to where I came from,
    /// while the keys are in the window.
    pub fn left_by(&self, key: &str) -> Option<ShellCommand> {
        let is_a_command = matches!(self.focus, Focus::Commands | Focus::Tab);
        let is_in_a_place = !self.came_from.is_empty();
        (key == "escape" && is_a_command && is_in_a_place).then_some(ShellCommand::LeavePlace)
    }

    /// The command that `key` runs that no feature has: in the list of every key and in the one of the factories, the
    /// ones that close it, and those of [`COMMANDS`] elsewhere.
    pub fn command_for(&self, key: &str) -> Option<ShellCommand> {
        let named = |focus| command_for(COMMANDS, key, focus);
        let place = || {
            let place = TabCommand::GoToPlace(place_of_the_tab(key)?);
            Some(ShellCommand::Tabs(place))
        };
        match &self.over {
            Over::Nothing => {
                let command = named(self.focus).or_else(place);
                command.filter(|it| self.shows_tabs() || !it.is_about_what_the_tabs_show())
            }
            // The "+" closes by its own key, and the whole palette takes its place by that of the palette.
            Over::Palette(palette) if *palette.page() == Page::NEW_TAB => {
                named(Focus::Commands).filter(|command| matches!(command, ShellCommand::Open(_)))
            }
            // The files close by their own key, which opens them from every other page too.
            Over::Palette(_) => {
                named(Focus::Commands).filter(|command| *command == ShellCommand::Open(Page::FILES))
            }
            Over::Dialog => None,
            Over::Keys if key == "escape" => Some(ShellCommand::ToggleKeys),
            Over::Factories if key == "escape" => Some(ShellCommand::ToggleFactories),
            Over::SessionMenu(_) if let Some(command) = MenuCommand::of_key(key) => {
                Some(ShellCommand::Menu(command))
            }
            Over::Keys | Over::Factories | Over::SessionMenu(_) => {
                named(Focus::Commands).filter(|command| {
                    matches!(command, ShellCommand::ToggleKeys | ShellCommand::Open(_))
                })
            }
        }
    }

    /// The head that counts as unread, which the streams are followed with.
    pub fn unread_counts(&self) -> UnreadCounts {
        self.counting
    }

    /// The screen that fills the main area.
    pub fn front(&self) -> Screen {
        self.front
    }

    /// Where the keys go now.
    pub fn focus(&self) -> Focus {
        self.focus
    }

    /// The part of the window that they are in, or come back to when what is open over it closes.
    pub fn area(&self) -> Area {
        let focus = match self.over {
            Over::Nothing => self.focus,
            Over::Palette(_)
            | Over::SessionMenu(_)
            | Over::Keys
            | Over::Factories
            | Over::Dialog => self.beneath,
        };
        match focus {
            Focus::Tab | Focus::Session | Focus::TextInPlace => Area::Main,
            Focus::Commands | Focus::Text | Focus::Menu => Area::List,
        }
    }

    /// The tabs of the main area.
    pub fn tabs(&self) -> TabsView<'_> {
        let mut view = self.tabs.view();
        if let Some((_, loading)) = self.loading {
            view.loading = loading;
        }
        view
    }

    /// What is in front in the open workspace, for this window to remember, once I went to a tab of it.
    pub fn in_front(&self) -> Option<InFront> {
        self.tabs.is_in_front()
    }

    /// The row that each session is at, as the tabs were last told.
    pub fn sessions_at(&self) -> &BTreeMap<SessionId, RowId> {
        self.tabs.sessions_at()
    }

    /// The tab in front.
    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.front()
    }

    /// How `stream` stands. The one of a change that the window does not look at is not open.
    pub fn connection(&self, stream: &Stream) -> Connection {
        self.followed(stream)
            .map_or(Connection::Connecting, |followed| followed.connection)
    }

    /// When `stream` was last known to be live: as it ended, or as it last said something while it is open. What it brought
    /// is as of this moment.
    pub fn live_at(&self, stream: &Stream) -> Option<Timestamp> {
        self.followed(stream)?.live_at
    }

    /// The changes that the window looks at.
    pub fn looking(&self) -> impl Iterator<Item = &ChangeRef> {
        self.looking.iter().map(|it| &it.change)
    }

    /// The daemon may be another one than before, so what the last one did not serve is asked for again.
    fn inbox_is_back(&mut self) -> Vec<ShellEffect> {
        let said_more = self.inbox_said_more();
        let mut is_asked_again = false;
        for looked_at in &mut self.looking {
            if looked_at.stream.connection == Connection::NotServed {
                *looked_at = LookedAt::opening(looked_at.change.clone());
                is_asked_again = true;
            }
        }
        match is_asked_again {
            true => vec![self.look()],
            false => said_more,
        }
    }

    /// A daemon that just started may be asked for a change before it has read which branches are there, and what the
    /// inbox says next may be those. Nothing is asked for a change that has no answer yet.
    fn inbox_said_more(&mut self) -> Vec<ShellEffect> {
        for looked_at in &mut self.looking {
            if looked_at.asking == Asking::Out {
                looked_at.asking = Asking::Overtaken;
            }
        }
        match self.looking.iter().any(LookedAt::stays_not_known) {
            true => vec![self.look()],
            false => Vec::new(),
        }
    }

    /// Follows the changes that the window looks at, which asks again for those that are not known. Until there is another
    /// answer, that one stands. One that said too much is left out until I refresh: it would be opened again, and say as
    /// much.
    fn look(&mut self) -> ShellEffect {
        for looked_at in &mut self.looking {
            if looked_at.stays_not_known() {
                looked_at.asking = Asking::Out;
            }
        }
        let follows = self.looking.iter().filter(|it| !it.said_too_much());
        ShellEffect::LookAt(follows.map(|it| it.change.clone()).collect())
    }

    fn looked_at_mut(&mut self, change: &ChangeRef) -> Option<&mut LookedAt> {
        self.looking.iter_mut().find(|it| it.change == *change)
    }

    fn changes_looked_at(&self) -> Vec<ChangeRef> {
        self.looking().cloned().collect()
    }

    fn followed(&self, stream: &Stream) -> Option<&Followed> {
        match stream {
            Stream::Inbox => Some(&self.inbox),
            Stream::Sessions => Some(&self.sessions),
            Stream::Fleet => Some(&self.fleet),
            Stream::Layouts => Some(&self.layouts),
            Stream::Mail => Some(&self.mail),
            Stream::Questions => Some(&self.questions),
            Stream::Journal => Some(&self.journal),
            Stream::Change(change) => {
                let mut looking = self.looking.iter();
                looking.find(|it| it.change == *change).map(|it| &it.stream)
            }
        }
    }

    fn followed_mut(&mut self, stream: &Stream) -> Option<&mut Followed> {
        match stream {
            Stream::Inbox => Some(&mut self.inbox),
            Stream::Sessions => Some(&mut self.sessions),
            Stream::Fleet => Some(&mut self.fleet),
            Stream::Layouts => Some(&mut self.layouts),
            Stream::Mail => Some(&mut self.mail),
            Stream::Questions => Some(&mut self.questions),
            Stream::Journal => Some(&mut self.journal),
            Stream::Change(change) => self.looked_at_mut(change).map(|it| &mut it.stream),
        }
    }
}
