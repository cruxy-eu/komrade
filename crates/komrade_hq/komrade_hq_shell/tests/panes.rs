//! The panes of the main area: splitting it, moving tabs from pane to pane, and what is in sight of them.

use komrade_hq_shell::{
    Focus, MenuAt, OpenWorkspace, PaneId, PanePlace, Room, RowId, SessionName, Shell, ShellCommand,
    ShellEffect, ShellInput, ShellStart, Tab, TabCommand, TabsEvent, Timestamp, WorkspaceKind,
};
use komrade_kernel::SessionId;

/// Room for two panes next to each other, and for four over each other.
const ROOM: Room = Room {
    width: 901,
    height: 801,
};

fn now() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn session(id: &str) -> Tab {
    Tab::Session(SessionId::from(id))
}

fn workspace(sessions: &[&str]) -> OpenWorkspace {
    let named = |id: &&str| SessionName {
        id: SessionId::from(*id),
        name: (*id).to_owned(),
    };
    OpenWorkspace {
        row: RowId::new("one"),
        name: "one".to_owned(),
        kind: WorkspaceKind::Workspace,
        sessions: sessions.iter().map(named).collect(),
        has_changes: true,
        directory: Some("/work/one".to_owned()),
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

fn open(shell: &mut Shell, sessions: &[&str]) -> Vec<TabsEvent> {
    let workspace = workspace(sessions);
    let ids = workspace.sessions.iter().map(|it| it.id.clone());
    let sessions_at = ids.map(|id| (id, workspace.row.clone())).collect();
    let open = Some(workspace);
    told(shell, ShellInput::Opened { open, sessions_at })
}

/// A window of [`ROOM`] on a workspace with these sessions, with the keys in the first one.
fn with(sessions: &[&str]) -> Shell {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Resized(ROOM), now());
    open(&mut shell, sessions);
    press(&mut shell, "t");
    shell
}

fn run(shell: &mut Shell, command: ShellCommand) -> Vec<TabsEvent> {
    told(shell, ShellInput::Command(command))
}

fn press(shell: &mut Shell, key: &str) -> Vec<TabsEvent> {
    let command = shell.command_for(key).expect("the key runs a command");
    run(shell, command)
}

/// The panes from the top left on, each with its tabs and the one that it shows in brackets, and mine with a star.
fn panes(shell: &Shell) -> String {
    let shown = shell.tabs();
    let panes = shown.panes.iter().map(|pane| {
        let tabs = pane.tabs.iter().map(|tab| match tab.in_front {
            true => format!("[{}]", tab.name),
            false => tab.name.to_owned(),
        });
        let tabs = tabs.collect::<Vec<_>>().join(" ");
        match pane.is_mine {
            true => format!("*{tabs}"),
            false => tabs,
        }
    });
    panes.collect::<Vec<_>>().join(" | ")
}

fn places(shell: &Shell) -> Vec<PanePlace> {
    let shown = shell.tabs();
    shown.panes.iter().map(|pane| pane.place).collect()
}

fn pane_with(shell: &Shell, tab: &Tab) -> PaneId {
    let shown = shell.tabs();
    let mut panes = shown.panes.iter();
    let with_it = panes.find(|pane| pane.tabs.iter().any(|it| it.tab == tab));
    with_it.expect("a pane has the tab").id
}

#[test]
fn a_tab_that_i_move_makes_a_pane_and_comes_back_when_it_goes_the_other_way() {
    let mut shell = with(&["a", "b"]);
    assert_eq!(panes(&shell), "*[a] b");

    let events = press(&mut shell, "cmd-shift-right");

    assert_eq!(panes(&shell), "[b] | *[a]");
    let b_beside_it = TabsEvent::InSight {
        row: Some(RowId::new("one")),
        tabs: vec![session("b"), session("a")],
        at: Some(session("a")),
        opened: Vec::new(),
    };
    assert_eq!(events, [b_beside_it], "I did not go to b");
    assert_eq!(shell.focus(), Focus::Session, "the keys go with it");
    let place = |left, width| PanePlace {
        left,
        top: 0,
        width,
        height: 801,
    };
    assert_eq!(places(&shell), [place(0, 450), place(451, 450)]);
    assert_eq!(shell.tabs().lines, [place(450, 1)]);

    // It is the only one of its pane, which would only be made again.
    assert_eq!(press(&mut shell, "cmd-shift-down"), []);
    press(&mut shell, "cmd-shift-left");
    assert_eq!(panes(&shell), "*b [a]");
}

#[test]
fn the_keys_of_a_pane_are_about_its_own_tabs_and_an_arrow_goes_to_the_next_one() {
    let mut shell = with(&["a", "b", "c"]);
    press(&mut shell, "cmd-shift-right");
    press(&mut shell, "cmd-shift-d");
    assert_eq!(panes(&shell), "[b] c | *a [Changes]");
    assert_eq!(shell.focus(), Focus::Tab);

    let events = press(&mut shell, "alt-cmd-left");
    let went_to_b = TabsEvent::InSight {
        row: Some(RowId::new("one")),
        tabs: vec![session("b"), Tab::Changes],
        at: Some(session("b")),
        opened: vec![session("b")],
    };
    assert_eq!(events, [went_to_b], "Changes was in sight already");
    assert_eq!(shell.focus(), Focus::Session);
    press(&mut shell, "cmd-2");
    assert_eq!(panes(&shell), "*b [c] | a [Changes]");
    press(&mut shell, "cmd-}");
    assert_eq!(panes(&shell), "*[b] c | a [Changes]", "around the end");
    assert_eq!(press(&mut shell, "alt-cmd-up"), [], "there is none");

    // A tab that is there is shown where it is.
    press(&mut shell, "cmd-shift-d");
    assert_eq!(panes(&shell), "[b] c | *a [Changes]");
}

#[test]
fn of_several_panes_that_way_the_closest_one_is_next() {
    let mut shell = with(&["a", "b", "c", "d"]);
    press(&mut shell, "cmd-shift-right");
    run(
        &mut shell,
        ShellCommand::Tabs(TabCommand::GoTo(session("b"))),
    );
    press(&mut shell, "cmd-shift-right");
    press(&mut shell, "cmd-shift-down");
    assert_eq!(panes(&shell), "[c] d | [a] | *[b]");

    press(&mut shell, "alt-cmd-left");
    assert_eq!(panes(&shell), "*[c] d | [a] | [b]");
    press(&mut shell, "alt-cmd-right");
    assert_eq!(panes(&shell), "[c] d | *[a] | [b]", "the upper one");
    press(&mut shell, "alt-cmd-down");
    assert_eq!(panes(&shell), "[c] d | [a] | *[b]");
}

#[test]
fn an_arrow_goes_to_the_pane_that_is_next_to_mine_and_skips_none() {
    let mut shell = with(&["a", "b", "c", "d", "e"]);
    let room = Room {
        width: 834,
        height: 900,
    };
    told(&mut shell, ShellInput::Resized(room));
    // A row of two, one over the whole width, and a row of two.
    for (id, key) in [
        ("d", "cmd-shift-down"),
        ("e", "cmd-shift-down"),
        ("a", "cmd-shift-up"),
        ("b", "cmd-shift-up"),
        ("b", "cmd-shift-right"),
        ("e", "cmd-shift-right"),
    ] {
        let go = TabCommand::GoTo(session(id));
        run(&mut shell, ShellCommand::Tabs(go));
        press(&mut shell, key);
    }
    assert_eq!(panes(&shell), "[a] | [b] | [c] | [d] | *[e]");

    press(&mut shell, "alt-cmd-up");
    assert_eq!(panes(&shell), "[a] | [b] | *[c] | [d] | [e]");
    press(&mut shell, "alt-cmd-up");
    assert_eq!(panes(&shell), "*[a] | [b] | [c] | [d] | [e]");
    press(&mut shell, "alt-cmd-right");
    press(&mut shell, "alt-cmd-down");
    assert_eq!(panes(&shell), "[a] | [b] | *[c] | [d] | [e]");
    press(&mut shell, "alt-cmd-down");
    assert_eq!(panes(&shell), "[a] | [b] | [c] | *[d] | [e]");
}

#[test]
fn a_pane_goes_with_its_last_tab_and_i_am_in_the_one_that_takes_its_room() {
    let mut shell = with(&["a", "b"]);
    press(&mut shell, "cmd-shift-right");
    let events = press(&mut shell, "cmd-w");
    assert_eq!(panes(&shell), "*[b]");
    assert_eq!(events[0], TabsEvent::SessionLeft(SessionId::from("a")));
    assert_eq!(shell.focus(), Focus::Session, "I closed it");

    // One whose session ended by itself takes the keys with it, and one beside me does not.
    for (ends, stays, focus) in [("a", "b", Focus::Commands), ("b", "a", Focus::Session)] {
        let mut shell = with(&["a", "b"]);
        press(&mut shell, "cmd-shift-right");
        assert_eq!(panes(&shell), "[b] | *[a]");
        open(&mut shell, &[stays]);
        assert_eq!(panes(&shell), format!("*[{stays}]"), "{ends} ended");
        assert_eq!(shell.focus(), focus, "{ends} ended");
    }
}

#[test]
fn panes_without_room_fold_into_one_and_come_back() {
    let mut shell = with(&["a", "b", "c"]);
    press(&mut shell, "cmd-shift-right");
    assert_eq!(panes(&shell), "[b] c | *[a]");

    let small = ShellInput::Resized(Room { width: 640, ..ROOM });
    let events = told(&mut shell, small);
    assert_eq!(panes(&shell), "*b c [a]");
    let a_alone = TabsEvent::InSight {
        row: Some(RowId::new("one")),
        tabs: vec![session("a")],
        at: Some(session("a")),
        opened: Vec::new(),
    };
    assert_eq!(events, [a_alone]);
    assert_eq!(shell.focus(), Focus::Session);
    assert_eq!(press(&mut shell, "cmd-shift-left"), [], "nothing moves");
    press(&mut shell, "cmd-2");
    assert_eq!(panes(&shell), "*b [c] a");

    told(&mut shell, ShellInput::Resized(Room { width: 641, ..ROOM }));
    assert_eq!(panes(&shell), "*b [c] | [a]");
    let widths: Vec<u32> = places(&shell).iter().map(|it| it.width).collect();
    assert_eq!(widths, [320, 320]);
}

#[test]
fn every_pane_is_as_large_as_it_has_to_be_where_two_halves_would_not_be() {
    let mut shell = with(&["a", "b", "c"]);
    told(
        &mut shell,
        ShellInput::Resized(Room {
            width: 1300,
            ..ROOM
        }),
    );
    press(&mut shell, "cmd-shift-right");
    run(
        &mut shell,
        ShellCommand::Tabs(TabCommand::GoTo(session("b"))),
    );
    press(&mut shell, "cmd-shift-left");
    assert_eq!(panes(&shell), "*[b] | [c] | [a]");

    told(
        &mut shell,
        ShellInput::Resized(Room {
            width: 1000,
            ..ROOM
        }),
    );
    let widths: Vec<u32> = places(&shell).iter().map(|it| it.width).collect();
    assert_eq!(widths, [320, 320, 358]);
}

/// Asks for a plain shell beside me, and returns what is to be started.
fn ask_beside(shell: &mut Shell) -> ShellStart {
    match press(shell, "cmd-d").as_slice() {
        [TabsEvent::ShellAsked(start)] => start.clone(),
        other => panic!("a shell is asked for, and nothing else: {other:?}"),
    }
}

fn started(shell: &mut Shell, start: ShellStart, session: &str) {
    let answer = Ok(SessionId::from(session));
    shell.handle(ShellInput::ShellAnswered { start, answer }, now());
}

#[test]
fn a_shell_beside_me_comes_in_a_pane_of_its_own_whichever_says_so_first() {
    let mut shell = with(&["a", "b"]);
    let start = ask_beside(&mut shell);
    started(&mut shell, start, "c");
    assert_eq!(panes(&shell), "*[a] b", "the list does not have it yet");
    open(&mut shell, &["a", "b", "c"]);
    assert_eq!(panes(&shell), "[a] b | *[c]");
    assert_eq!(shell.focus(), Focus::Session);

    let mut shell = with(&["a"]);
    let start = ask_beside(&mut shell);
    open(&mut shell, &["a", "c"]);
    assert_eq!(panes(&shell), "*[a] c");
    started(&mut shell, start, "c");
    assert_eq!(panes(&shell), "[a] | *[c]");
}

#[test]
fn an_arrow_that_leads_nowhere_leaves_the_shell_that_i_wait_for_to_come_beside_me() {
    for key in ["alt-cmd-right", "cmd-shift-right"] {
        let mut shell = with(&["a"]);
        let start = ask_beside(&mut shell);
        assert_eq!(press(&mut shell, key), [], "there is no pane");
        open(&mut shell, &["a", "c"]);
        started(&mut shell, start, "c");
        assert_eq!(panes(&shell), "[a] | *[c]", "{key}");
    }
}

#[test]
fn a_shell_beside_me_starts_only_where_there_is_room_and_without_a_tab_it_comes_here() {
    let mut shell = with(&["a"]);
    told(&mut shell, ShellInput::Resized(Room { width: 640, ..ROOM }));
    assert_eq!(press(&mut shell, "cmd-d"), []);
    assert_eq!(shell.told(now()), Some("No room for another pane"));

    press(&mut shell, "cmd-w");
    let start = ask_beside(&mut shell);
    open(&mut shell, &["a", "b"]);
    started(&mut shell, start, "b");
    assert_eq!(panes(&shell), "*[b]");

    // The room went while it started.
    told(&mut shell, ShellInput::Resized(ROOM));
    let start = ask_beside(&mut shell);
    told(&mut shell, ShellInput::Resized(Room { width: 640, ..ROOM }));
    open(&mut shell, &["a", "b", "c"]);
    started(&mut shell, start, "c");
    assert_eq!(panes(&shell), "*b [c]");
}

#[test]
fn the_menu_moves_the_tab_to_the_right_and_to_each_pane_that_is_there() {
    let moves = |shell: &mut Shell, id: &str| {
        let session = SessionId::from(id);
        let at = MenuAt::Button;
        run(shell, ShellCommand::OpenSessionMenu { session, at });
        let menu = shell.session_menu().expect("the menu is open");
        let lines = menu.lines.into_iter().map(|line| line.title);
        let moves: Vec<String> = lines.filter(|line| line.starts_with("Move")).collect();
        press(shell, "escape");
        moves
    };
    let mut shell = with(&["a"]);
    assert!(moves(&mut shell, "a").is_empty(), "it is the only one");

    let mut shell = with(&["a", "b"]);
    assert_eq!(moves(&mut shell, "a"), ["Move the tab right"]);
    press(&mut shell, "cmd-shift-right");
    assert_eq!(moves(&mut shell, "a"), ["Move the tab left"]);
    assert_eq!(moves(&mut shell, "b"), ["Move the tab right"]);
    assert_eq!(panes(&shell), "*[b] | [a]", "the menu goes to its tab");
}

#[test]
fn the_plus_of_another_pane_opens_there() {
    let mut shell = with(&["a", "b"]);
    press(&mut shell, "cmd-shift-right");
    press(&mut shell, "cmd-w");
    open(&mut shell, &["a", "b", "c"]);
    press(&mut shell, "cmd-shift-right");
    assert_eq!(panes(&shell), "[c] | *[b]");

    let pane = pane_with(&shell, &session("c"));
    run(&mut shell, ShellCommand::OpenNewTabIn(pane));
    assert_eq!(shell.focus(), Focus::Menu);
    let command = ShellCommand::Tabs(TabCommand::GoTo(session("a")));
    run(&mut shell, command);
    assert_eq!(panes(&shell), "*c [a] | [b]");
}
