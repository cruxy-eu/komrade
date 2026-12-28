//! The tabs of the main area, and who has the keys as I go through them.

use komrade_hq_shell::{
    Area, Focus, OpenWorkspace, RowId, SelectedBy, SessionName, Shell, ShellCommand, ShellEffect,
    ShellInput, Tab, TabCommand, TabsEvent, Timestamp, WorkspaceKind,
};
use komrade_kernel::SessionId;

fn now() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn session(id: &str) -> Tab {
    Tab::Session(SessionId::from(id))
}

fn workspace(row: &str, sessions: &[&str]) -> OpenWorkspace {
    let named = |id: &&str| SessionName {
        id: SessionId::from(*id),
        name: format!("the {id}"),
    };
    OpenWorkspace {
        row: RowId::new(row),
        name: row.to_owned(),
        kind: WorkspaceKind::Workspace,
        sessions: sessions.iter().map(named).collect(),
        has_changes: true,
    }
}

fn told(shell: &mut Shell, input: ShellInput) -> Vec<TabsEvent> {
    let effects = shell.handle(input, now()).into_iter();
    effects
        .map(|effect| match effect {
            ShellEffect::Tell(event) => event,
            effect => panic!("the tabs ask nothing of the app: {effect:?}"),
        })
        .collect()
}

fn open(shell: &mut Shell, workspace: OpenWorkspace) -> Vec<TabsEvent> {
    told(shell, ShellInput::Opened(Some(workspace)))
}

fn run(shell: &mut Shell, command: TabCommand) -> Vec<TabsEvent> {
    told(shell, ShellInput::Command(ShellCommand::Tabs(command)))
}

/// What `key` does.
fn press(shell: &mut Shell, key: &str) -> Vec<TabsEvent> {
    let command = shell.command_for(key).expect("the key runs a command");
    told(shell, ShellInput::Command(command))
}

/// The names of the tabs, the one in front in brackets.
fn tabs(shell: &Shell) -> String {
    let tabs = shell.tabs().tabs;
    let names = tabs.iter().map(|tab| match tab.in_front {
        true => format!("[{}]", tab.name),
        false => tab.name.to_owned(),
    });
    names.collect::<Vec<_>>().join(" ")
}

fn in_front(row: &str, tab: Option<Tab>, by: SelectedBy) -> TabsEvent {
    let row = Some(RowId::new(row));
    TabsEvent::InFront { row, tab, by }
}

#[test]
fn a_workspace_opens_with_a_tab_for_each_session_and_changes_joins_them_when_i_ask() {
    let mut shell = Shell::new();

    let events = open(&mut shell, workspace("one", &["a", "b"]));

    let first = in_front("one", Some(session("a")), SelectedBy::Itself);
    assert_eq!(events, [first]);
    assert_eq!(tabs(&shell), "[the a] the b");
    assert_eq!(shell.focus(), Focus::Commands, "nothing takes the keys");

    let events = press(&mut shell, "cmd-shift-d");
    let changes = in_front("one", Some(Tab::Changes), SelectedBy::Me);
    assert_eq!(events, [changes, TabsEvent::KeysTaken]);
    assert_eq!(tabs(&shell), "the a the b [Changes]");
    assert_eq!(shell.focus(), Focus::Tab);

    press(&mut shell, "cmd-2");
    assert_eq!(tabs(&shell), "the a [the b] Changes");
    assert_eq!(shell.focus(), Focus::Session);
    assert_eq!(shell.command_for("t"), None, "it is typed into the session");

    press(&mut shell, "cmd-l");
    assert_eq!(shell.area(), Area::List);
    press(&mut shell, "t");
    assert_eq!(shell.focus(), Focus::Session, "T goes back into it");
    press(&mut shell, "cmd-}");
    press(&mut shell, "cmd-}");
    assert_eq!(tabs(&shell), "[the a] the b Changes", "around the end");
}

#[test]
fn a_closed_tab_lets_go_of_its_session_until_i_go_to_it_and_stays_closed_meanwhile() {
    let mut shell = Shell::new();
    open(&mut shell, workspace("one", &["a", "b"]));
    press(&mut shell, "t");

    let events = press(&mut shell, "cmd-w");

    let left = TabsEvent::SessionLeft(SessionId::from("a"));
    let next = in_front("one", Some(session("b")), SelectedBy::Me);
    assert_eq!(events, [left, next]);
    assert_eq!(shell.focus(), Focus::Session);

    press(&mut shell, "cmd-w");
    assert_eq!(tabs(&shell), "");
    assert_eq!(shell.focus(), Focus::Commands, "there is no tab for them");

    open(&mut shell, workspace("two", &[]));
    open(&mut shell, workspace("one", &["a", "b"]));
    assert_eq!(tabs(&shell), "");

    press(&mut shell, "t");
    assert_eq!(tabs(&shell), "[the a]");
}

#[test]
fn a_session_that_ends_takes_the_keys_to_the_list_and_not_into_another_session() {
    let mut shell = Shell::new();
    open(&mut shell, workspace("one", &["a", "b"]));
    press(&mut shell, "t");

    let events = open(&mut shell, workspace("one", &["b"]));

    let left = TabsEvent::SessionLeft(SessionId::from("a"));
    let next = in_front("one", Some(session("b")), SelectedBy::Itself);
    assert_eq!(events, [left, next]);
    assert_eq!(shell.focus(), Focus::Commands);

    // One that starts has a tab at the end, and takes neither the front nor the keys.
    press(&mut shell, "t");
    let events = open(&mut shell, workspace("one", &["c", "b"]));
    assert_eq!(events, []);
    assert_eq!(tabs(&shell), "[the b] the c");
    assert_eq!(shell.focus(), Focus::Session);
}

#[test]
fn another_workspace_has_its_own_tabs_and_going_to_it_puts_the_keys_in_the_list() {
    let mut shell = Shell::new();
    open(&mut shell, workspace("one", &["a", "b"]));
    press(&mut shell, "cmd-2");

    open(&mut shell, workspace("two", &["c"]));
    assert_eq!(tabs(&shell), "[the c]");
    assert_eq!(shell.focus(), Focus::Commands);

    open(&mut shell, workspace("one", &["a", "b"]));
    assert_eq!(tabs(&shell), "the a [the b]");
}

#[test]
fn a_pull_request_with_no_workspace_has_changes_alone() {
    let mut shell = Shell::new();
    let alone = OpenWorkspace {
        kind: WorkspaceKind::PullRequestAlone,
        ..workspace("one", &[])
    };
    open(&mut shell, alone.clone());
    assert_eq!(tabs(&shell), "[Changes]");

    run(&mut shell, TabCommand::Close(Tab::Changes));
    open(&mut shell, alone);
    assert_eq!(tabs(&shell), "", "I closed it");

    let without = workspace("two", &[]);
    open(&mut shell, without);
    assert_eq!(tabs(&shell), "", "Changes comes when I ask for it");
}

#[test]
fn what_is_open_over_a_session_gives_the_keys_back_to_it() {
    let mut shell = Shell::new();
    open(&mut shell, workspace("one", &["a"]));
    press(&mut shell, "t");

    press(&mut shell, "cmd-k");
    assert_eq!(shell.focus(), Focus::Menu);
    assert_eq!(shell.area(), Area::Main);
    shell.handle(
        ShellInput::Command(ShellCommand::Open(komrade_hq_shell::Page::EVERYTHING)),
        now(),
    );
    shell.handle(ShellInput::DialogOpened, now());
    shell.handle(ShellInput::DialogClosed, now());
    assert_eq!(shell.focus(), Focus::Session);
}
