//! The tabs of the main area, and who has the keys as I go through them.

use komrade_hq_shell::{
    Area, Focus, OpenWorkspace, RowId, Screen, SelectedBy, SessionName, Shell, ShellCommand,
    ShellEffect, ShellInput, StartedBy, Tab, TabCommand, TabsEvent, Timestamp, WorkspaceKind,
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
        started_by: StartedBy::NotKnown,
    };
    OpenWorkspace {
        row: RowId::new(row),
        address: None,
        name: row.to_owned(),
        kind: WorkspaceKind::Workspace,
        sessions: sessions.iter().map(named).collect(),
        has_changes: true,
        directory: Some(format!("/work/{row}")),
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

/// Opens `workspace`, which has these sessions now. Those of every other one stay where they are.
fn open(shell: &mut Shell, workspace: OpenWorkspace) -> Vec<TabsEvent> {
    let mut sessions_at = shell.sessions_at().clone();
    sessions_at.retain(|_, row| *row != workspace.row);
    let ids = workspace.sessions.iter().map(|it| it.id.clone());
    sessions_at.extend(ids.map(|id| (id, workspace.row.clone())));
    let open = Some(workspace);
    told(shell, ShellInput::Opened { open, sessions_at })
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
    let shown = shell.tabs();
    let tabs = &shown.mine().expect("there is a pane").tabs;
    let names = tabs.iter().map(|tab| match tab.in_front {
        true => format!("[{}]", tab.name),
        false => tab.name.to_owned(),
    });
    names.collect::<Vec<_>>().join(" ")
}

fn in_front(row: &str, tab: Option<Tab>, by: SelectedBy) -> TabsEvent {
    let tabs: Vec<Tab> = tab.clone().into_iter().collect();
    TabsEvent::InSight {
        row: Some(RowId::new(row)),
        opened: match by {
            SelectedBy::Me => tabs.clone(),
            SelectedBy::Itself => Vec::new(),
        },
        tabs,
        at: tab,
    }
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
fn a_session_that_goes_to_another_workspace_has_its_tab_there_and_leaves_with_the_last_one() {
    let mut shell = Shell::new();
    open(&mut shell, workspace("one", &["a", "b"]));
    open(&mut shell, workspace("two", &["c"]));

    // It comes to the open one, while the one it leaves is not open.
    let events = open(&mut shell, workspace("two", &["c", "a"]));
    assert_eq!(events, [], "nothing lets go of it");
    assert_eq!(tabs(&shell), "[the c] the a");
    let events = open(&mut shell, workspace("one", &["b"]));
    let first = in_front("one", Some(session("b")), SelectedBy::Itself);
    assert_eq!(events, [first]);
    assert_eq!(tabs(&shell), "[the b]");

    // The other one is gone, and I never open it again.
    let at_one = [(SessionId::from("b"), RowId::new("one"))];
    let events = told(
        &mut shell,
        ShellInput::Opened {
            open: Some(workspace("one", &["b"])),
            sessions_at: at_one.into(),
        },
    );
    let left = |id| TabsEvent::SessionLeft(SessionId::from(id));
    assert_eq!(events, [left("a"), left("c")]);
}

#[test]
fn a_tab_that_i_closed_stays_closed_when_its_session_was_missing_for_a_while() {
    let mut shell = Shell::new();
    open(&mut shell, workspace("one", &["a", "b"]));
    press(&mut shell, "t");
    press(&mut shell, "cmd-w");
    open(&mut shell, workspace("one", &["b"]));
    open(&mut shell, workspace("one", &["a", "b"]));
    assert_eq!(tabs(&shell), "[the b]");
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

fn show(shell: &mut Shell, screen: Screen) -> Vec<ShellEffect> {
    shell.handle(ShellInput::Command(ShellCommand::Show(screen)), now())
}

#[test]
fn a_place_covers_the_tabs_and_gives_them_back_with_the_keys_where_they_were() {
    let mut shell = Shell::new();
    open(&mut shell, workspace("one", &["a"]));
    press(&mut shell, "t");
    assert_eq!(shell.focus(), Focus::Session);
    let nothing_in_sight = TabsEvent::InSight {
        row: Some(RowId::new("one")),
        tabs: Vec::new(),
        at: None,
        opened: Vec::new(),
    };

    let effects = show(&mut shell, Screen::WalkieTalkie);
    let covered = [
        ShellEffect::CameToTheFront(Screen::WalkieTalkie),
        ShellEffect::Tell(nothing_in_sight.clone()),
    ];
    assert_eq!(effects, covered);
    assert_eq!(shell.focus(), Focus::Tab);

    let events = open(&mut shell, workspace("one", &["a", "b"]));
    let shows_a_tab =
        |it: &TabsEvent| matches!(it, TabsEvent::InSight { tabs, .. } if !tabs.is_empty());
    assert!(!events.iter().any(shows_a_tab), "{events:?}");
    assert_eq!(shell.focus(), Focus::Tab, "a session takes no keys from it");

    let effects = show(&mut shell, Screen::Workspace);
    let back = ShellEffect::Tell(in_front("one", Some(session("a")), SelectedBy::Itself));
    assert_eq!(
        effects,
        [ShellEffect::CameToTheFront(Screen::Workspace), back]
    );
    assert_eq!(shell.focus(), Focus::Session);
}

#[test]
fn a_session_that_ends_behind_a_place_gives_the_keys_to_the_list_and_not_to_another_session() {
    let the_other_session = workspace("one", &["b"]);
    let the_next_workspace = workspace("two", &["c"]);
    for (place, takes_its_place) in [
        (Screen::Questions, the_other_session.clone()),
        (Screen::WalkieTalkie, the_other_session),
        (Screen::WalkieTalkie, the_next_workspace),
    ] {
        let mut shell = Shell::new();
        open(&mut shell, workspace("one", &["a", "b"]));
        press(&mut shell, "t");
        assert_eq!(shell.focus(), Focus::Session);
        show(&mut shell, place);

        open(&mut shell, takes_its_place);
        assert_eq!(shell.focus(), Focus::Tab, "the place keeps the keys");

        let leave = ShellInput::Command(ShellCommand::LeavePlace);
        shell.handle(leave, now());
        assert_eq!(shell.front(), Screen::Workspace);
        assert_eq!(shell.focus(), Focus::Commands, "{place:?}");
    }
}

#[test]
fn a_tab_that_i_go_to_leaves_the_place_and_one_that_i_would_close_stays() {
    let mut shell = Shell::new();
    open(&mut shell, workspace("one", &["a"]));
    show(&mut shell, Screen::WalkieTalkie);

    let close = ShellInput::Command(ShellCommand::Tabs(TabCommand::CloseFront));
    assert_eq!(shell.handle(close, now()), []);
    for key in ["cmd-w", "cmd-1", "cmd-}", "cmd-d", "cmd-t", "alt-cmd-left"] {
        assert_eq!(shell.command_for(key), None, "{key} is about a tab");
    }
    assert_eq!(shell.front(), Screen::WalkieTalkie);

    let go = ShellCommand::Tabs(TabCommand::GoTo(session("a")));
    shell.handle(ShellInput::Command(go), now());
    assert_eq!(shell.front(), Screen::Workspace);
    assert_eq!(tabs(&shell), "[the a]");
    assert_eq!(shell.focus(), Focus::Session);
}
