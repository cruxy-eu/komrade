//! The panes of the main area: splitting it, moving tabs from pane to pane, and what is in sight of them.

use komrade_hq_shell::{
    Direction, DragCommand, Focus, LandsAt, MenuAt, OpenWorkspace, PaneId, PanePlace, Pointer,
    Room, RowId, Screen, SessionName, SessionStart, Shell, ShellCommand, ShellEffect, ShellInput,
    StartAnswer, StartedBy, Tab, TabCommand, TabPlace, TabsEvent, Timestamp, WorkspaceKind,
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
        started_by: StartedBy::NotKnown,
    };
    OpenWorkspace {
        row: RowId::new("one"),
        address: None,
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
    let lines: Vec<PanePlace> = shell.tabs().lines.iter().map(|it| it.place).collect();
    assert_eq!(lines, [place(450, 1)]);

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
fn a_session_of_another_pane_that_ends_behind_a_place_leaves_the_keys_to_mine() {
    let mut shell = with(&["a", "b"]);
    press(&mut shell, "cmd-shift-right");
    assert_eq!(panes(&shell), "[b] | *[a]");
    let place = ShellCommand::Show(Screen::Questions);
    shell.handle(ShellInput::Command(place), now());

    open(&mut shell, &["a"]);
    shell.handle(ShellInput::Command(ShellCommand::LeavePlace), now());
    assert_eq!(panes(&shell), "*[a]");
    assert_eq!(shell.focus(), Focus::Session);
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

fn drag(shell: &mut Shell, command: DragCommand) -> Vec<TabsEvent> {
    run(shell, ShellCommand::Drag(command))
}

/// How wide a tab is drawn here, the first one at the left of its pane.
const TAB: u32 = 100;

/// Holds `tab` at `(x, y)`, over tabs of [`TAB`] each.
fn hold(shell: &mut Shell, tab: Tab, (x, y): (i32, i32)) -> Option<LandsAt> {
    let shown = shell.tabs();
    let tabs = shown.panes.iter().flat_map(|pane| {
        let lefts = (pane.place.left..).step_by(TAB as usize);
        let tabs = pane.tabs.iter().zip(lefts);
        tabs.map(|(shown, left)| TabPlace {
            tab: shown.tab.clone(),
            left,
            width: TAB,
        })
    });
    let tabs = tabs.collect();
    let row = RowId::new("one");
    let at = Pointer { x, y };
    let command = DragCommand::Tab { row, tab, at, tabs };
    assert_eq!(drag(shell, command), []);
    shell.tabs().dragged.expect("it is held").lands_at
}

/// Drags `tab` to `(x, y)`, and lets go of it there.
fn drop_at(shell: &mut Shell, tab: &str, at: (i32, i32)) -> Vec<TabsEvent> {
    hold(shell, session(tab), at);
    let events = drag(shell, DragCommand::Drop);
    assert_eq!(shell.tabs().dragged, None);
    events
}

fn line_at(left: u32) -> Option<LandsAt> {
    Some(LandsAt::Line(PanePlace {
        left,
        top: 9,
        width: 2,
        height: 28,
    }))
}

fn room_at(left: u32, top: u32, width: u32, height: u32) -> Option<LandsAt> {
    Some(LandsAt::Room(PanePlace {
        left,
        top,
        width,
        height,
    }))
}

#[test]
fn a_tab_lands_before_the_one_whose_first_half_the_mouse_is_on() {
    let mut shell = with(&["a", "b", "c"]);
    assert_eq!(hold(&mut shell, session("c"), (40, 20)), line_at(0));
    assert_eq!(hold(&mut shell, session("c"), (60, 20)), line_at(98));
    assert_eq!(panes(&shell), "*[a] b c", "it is held still");

    drag(&mut shell, DragCommand::Drop);
    assert_eq!(panes(&shell), "*a [c] b");
    assert_eq!(shell.focus(), Focus::Session, "it has the keys");
    drop_at(&mut shell, "a", (800, 20));
    assert_eq!(panes(&shell), "*c b [a]");

    // On both sides of its own place it stays, and so does the one in front.
    for x in [120, 240] {
        assert_eq!(hold(&mut shell, session("b"), (x, 20)), None);
        assert_eq!(drag(&mut shell, DragCommand::Drop), []);
        assert_eq!(panes(&shell), "*c b [a]");
    }
}

#[test]
fn a_tab_lands_in_the_row_of_another_pane_or_after_its_tabs() {
    let mut shell = with(&["a", "b", "c", "d"]);
    press(&mut shell, "cmd-shift-right");
    assert_eq!(panes(&shell), "[b] c d | *[a]");

    assert_eq!(hold(&mut shell, session("c"), (460, 20)), line_at(449));
    drag(&mut shell, DragCommand::Drop);
    assert_eq!(panes(&shell), "[b] d | *[c] a");

    // The middle of a pane, under its row.
    let body = room_at(451, 46, 450, 755);
    assert_eq!(hold(&mut shell, session("d"), (670, 400)), body);
    drag(&mut shell, DragCommand::Drop);
    assert_eq!(panes(&shell), "[b] | *c a [d]");
    assert_eq!(hold(&mut shell, session("a"), (670, 400)), None, "its own");

    // The last one takes its pane with it.
    drop_at(&mut shell, "b", (670, 400));
    assert_eq!(panes(&shell), "*c a d [b]");
}

#[test]
fn a_tab_lands_in_a_new_pane_at_the_edge_that_the_mouse_is_nearest_to() {
    for (at, room, after) in [
        ((50, 400), room_at(0, 0, 450, 801), "*[b] | [a] c"),
        ((850, 400), room_at(451, 0, 450, 801), "[a] c | *[b]"),
        ((450, 60), room_at(0, 0, 901, 400), "*[b] | [a] c"),
        ((450, 790), room_at(0, 401, 901, 400), "[a] c | *[b]"),
    ] {
        let mut shell = with(&["a", "b", "c"]);
        assert_eq!(hold(&mut shell, session("b"), at), room, "{at:?}");
        drag(&mut shell, DragCommand::Drop);
        assert_eq!(panes(&shell), after, "{at:?}");
    }

    let mut shell = with(&["a"]);
    assert_eq!(hold(&mut shell, session("a"), (50, 400)), None, "alone");
    assert_eq!(hold(&mut shell, session("a"), (50, -5)), None, "outside");
}

#[test]
fn an_edge_at_which_no_pane_fits_offers_none() {
    let mut shell = with(&["a", "b", "c"]);
    press(&mut shell, "cmd-shift-right");
    assert_eq!(panes(&shell), "[b] c | *[a]");

    // Each pane is 450 wide, so another one fits over it or under it alone.
    let in_it = room_at(451, 46, 450, 755);
    assert_eq!(hold(&mut shell, session("c"), (460, 400)), in_it);
    let under_it = room_at(451, 401, 450, 400);
    assert_eq!(hold(&mut shell, session("c"), (670, 770)), under_it);
}

#[test]
fn at_an_edge_of_the_main_area_a_tab_lands_beside_all_the_panes() {
    let mut shell = with(&["a", "b", "c"]);
    press(&mut shell, "cmd-shift-right");
    let under_all = room_at(0, 401, 901, 400);
    assert_eq!(hold(&mut shell, session("c"), (200, 790)), under_all);
    drag(&mut shell, DragCommand::Drop);
    assert_eq!(panes(&shell), "[b] | [a] | *[c]");
    let last = places(&shell)[2];
    assert_eq!((last.left, last.width, last.height), (0, 901, 400));

    // Three next to each other do not fit.
    assert_eq!(
        hold(&mut shell, session("c"), (5, 200)),
        room_at(0, 46, 450, 354)
    );
}

#[test]
fn a_tab_that_i_let_go_of_stays_and_one_that_is_gone_lands_nowhere() {
    let mut shell = with(&["a", "b"]);
    hold(&mut shell, session("b"), (850, 400));
    assert_eq!(drag(&mut shell, DragCommand::LetGo), []);
    assert_eq!(drag(&mut shell, DragCommand::Drop), []);
    assert_eq!(panes(&shell), "*[a] b");

    hold(&mut shell, session("b"), (850, 400));
    open(&mut shell, &["a"]);
    assert_eq!(shell.tabs().dragged, None);
    assert_eq!(drag(&mut shell, DragCommand::Drop), []);
    assert_eq!(panes(&shell), "*[a]");
}

#[test]
fn the_changes_that_i_hold_are_those_of_the_workspace_i_took_them_from() {
    let mut shell = with(&["a"]);
    press(&mut shell, "cmd-shift-d");
    let hold = |shell: &mut Shell| {
        let row = RowId::new("one");
        let (tab, at, tabs) = (Tab::Changes, Pointer { x: 850, y: 400 }, Vec::new());
        assert_eq!(drag(shell, DragCommand::Tab { row, tab, at, tabs }), []);
        shell.tabs().dragged.is_some()
    };
    assert!(hold(&mut shell));

    let open = Some(OpenWorkspace {
        row: RowId::new("two"),
        ..workspace(&["b"])
    });
    let sessions_at = [("a", "one"), ("b", "two")];
    let sessions_at = sessions_at.map(|(id, row)| (SessionId::from(id), RowId::new(row)));
    let sessions_at = sessions_at.into_iter().collect();
    shell.handle(ShellInput::Opened { open, sessions_at }, now());
    press(&mut shell, "cmd-shift-d");
    assert_eq!(panes(&shell), "*b [Changes]");
    assert!(!hold(&mut shell));
    assert_eq!(drag(&mut shell, DragCommand::Drop), []);
    assert_eq!(panes(&shell), "*b [Changes]");
}

#[test]
fn a_pane_that_would_stand_where_it_stands_lands_nowhere() {
    let mut shell = with(&["a", "b", "c"]);
    let height = 1601;
    told(&mut shell, ShellInput::Resized(Room { height, ..ROOM }));
    press(&mut shell, "cmd-shift-down");
    drop_at(&mut shell, "b", (450, 60));
    assert_eq!(panes(&shell), "*[b] | [c] | [a]");
    let line = shell.tabs().lines[0].id;
    let at = Pointer { x: 0, y: 380 };
    drag(&mut shell, DragCommand::Line { line, at });
    let before = places(&shell);

    let above = |place: &PanePlace| (450, place.top as i32 + 60);
    let under = |place: &PanePlace| (450, (place.top + place.height) as i32 - 30);
    for (tab, at) in [
        ("b", above(&before[1])),
        ("c", under(&before[0])),
        ("c", above(&before[2])),
        ("a", under(&before[1])),
        ("a", (450, 1595)),
    ] {
        assert_eq!(hold(&mut shell, session(tab), at), None, "{tab} at {at:?}");
        assert_eq!(drag(&mut shell, DragCommand::Drop), []);
        assert_eq!(places(&shell), before);
    }
    assert_ne!(hold(&mut shell, session("a"), above(&before[0])), None);
}

#[test]
fn a_tab_that_i_drag_is_opened_and_the_one_it_leaves_behind_is_not() {
    let mut shell = with(&["a", "b"]);
    let in_sight = |tabs: Vec<Tab>, at: &str, opened: Vec<Tab>| TabsEvent::InSight {
        row: Some(RowId::new("one")),
        tabs,
        at: Some(session(at)),
        opened,
    };
    let drops = drop_at(&mut shell, "a", (850, 400));
    let both = vec![session("b"), session("a")];
    assert_eq!(drops, [in_sight(both, "a", Vec::new())]);

    let mut shell = with(&["a", "b"]);
    let drops = drop_at(&mut shell, "b", (850, 400));
    let both = vec![session("a"), session("b")];
    assert_eq!(drops, [in_sight(both, "b", vec![session("b")])]);
}

#[test]
fn folded_panes_take_a_tab_in_their_row_alone() {
    let mut shell = with(&["a", "b", "c"]);
    press(&mut shell, "cmd-shift-right");
    told(&mut shell, ShellInput::Resized(Room { width: 640, ..ROOM }));
    assert_eq!(panes(&shell), "*b c [a]");
    assert_eq!(hold(&mut shell, session("b"), (600, 400)), None);

    // Before a, where it is: that it would be in the pane of a then is not to be seen.
    assert_eq!(hold(&mut shell, session("c"), (210, 20)), None);
    assert_eq!(drag(&mut shell, DragCommand::Drop), []);
    told(&mut shell, ShellInput::Resized(ROOM));
    assert_eq!(panes(&shell), "[b] c | *[a]");
    told(&mut shell, ShellInput::Resized(Room { width: 640, ..ROOM }));

    drop_at(&mut shell, "b", (600, 20));
    assert_eq!(panes(&shell), "*c a [b]");
    told(&mut shell, ShellInput::Resized(ROOM));
    assert_eq!(panes(&shell), "[c] | *a [b]");
}

#[test]
fn a_line_goes_with_the_mouse_as_far_as_the_panes_allow_and_its_share_stays() {
    let mut shell = with(&["a", "b", "c"]);
    press(&mut shell, "cmd-shift-right");
    let drag_to = |shell: &mut Shell, x: i32| {
        let line = shell.tabs().lines[0].id;
        let at = Pointer { x, y: 100 };
        assert_eq!(drag(shell, DragCommand::Line { line, at }), []);
    };
    let widths = |shell: &Shell| -> Vec<u32> {
        let places = places(shell).into_iter();
        places.map(|it| it.width).collect()
    };
    drag_to(&mut shell, 400);
    assert_eq!(widths(&shell), [400, 500]);
    assert_eq!(shell.tabs().lines[0].place.left, 400);
    drag_to(&mut shell, -50);
    assert_eq!(widths(&shell), [320, 580]);
    drag_to(&mut shell, 5000);
    assert_eq!(widths(&shell), [580, 320]);

    drag_to(&mut shell, 360);
    let wide = |width| ShellInput::Resized(Room { width, ..ROOM });
    told(&mut shell, wide(1801));
    assert_eq!(widths(&shell), [720, 1080]);
    told(&mut shell, wide(700));
    assert_eq!(widths(&shell), [320, 379]);
    told(&mut shell, wide(901));
    assert_eq!(widths(&shell), [360, 540], "it comes back");

    let line = shell.tabs().lines[0].id;
    drag(&mut shell, DragCommand::Halve(line));
    assert_eq!(widths(&shell), [450, 450]);
}

#[test]
fn the_line_that_i_drag_is_the_one_that_moves() {
    let mut shell = with(&["a", "b", "c"]);
    press(&mut shell, "cmd-shift-right");
    let go = TabCommand::GoTo(session("b"));
    run(&mut shell, ShellCommand::Tabs(go));
    press(&mut shell, "cmd-shift-down");
    assert_eq!(panes(&shell), "[c] | *[b] | [a]");
    let lines: Vec<Direction> = shell.tabs().lines.iter().map(|it| it.direction).collect();
    assert_eq!(lines, [Direction::Down, Direction::Across]);

    let line = shell.tabs().lines[0].id;
    let at = Pointer { x: 0, y: 300 };
    drag(&mut shell, DragCommand::Line { line, at });
    let sizes = places(&shell).into_iter().map(|it| (it.width, it.height));
    let sizes: Vec<(u32, u32)> = sizes.collect();
    assert_eq!(sizes, [(450, 300), (450, 500), (450, 801)]);
}

/// Asks for a plain shell beside me, and returns what is to be started.
fn ask_beside(shell: &mut Shell) -> SessionStart {
    match press(shell, "cmd-d").as_slice() {
        [TabsEvent::StartAsked(start)] => start.clone(),
        other => panic!("a shell is asked for, and nothing else: {other:?}"),
    }
}

fn started(shell: &mut Shell, start: SessionStart, session: &str) {
    let answer = StartAnswer::Started(SessionId::from(session));
    shell.handle(ShellInput::StartAnswered { start, answer }, now());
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
    assert_eq!(panes(&shell), "*[a]", "it may be the one I wait for");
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
