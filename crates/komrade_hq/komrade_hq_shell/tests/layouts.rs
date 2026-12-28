//! How the tabs of a workspace are laid out as the daemon keeps it: drawn at once, and changed one thing after another.

use std::collections::BTreeSet;

use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_shell::{
    DragCommand, Failure, Focus, InFront, LOADS_QUIETLY_FOR, LayoutAnswer, LayoutRequest, LineId,
    Loading, MenuAt, MenuCommand, NewSession, OpenWorkspace, PanePlace, Pointer, Refusal, Room,
    RowId, SessionName, SessionStart, Shell, ShellCommand, ShellEffect, ShellInput, StartAnswer,
    Stream, Tab, TabCommand, TabsEvent, Timestamp, WorkspaceKind,
};
use komrade_kernel::{SessionId, WorkspaceAddress};
use komrade_workspaces_api::{
    ChangeLayoutError, Direction, LaidOut, LayoutChange, LayoutList, Pane, PaneId, PaneTab,
    PaneTree, Split, SplitId, TabPlace, Way, WorkspaceLayout,
};

const ROOM: Room = Room {
    width: 901,
    height: 801,
};

fn now() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn address() -> WorkspaceAddress {
    "platform/fix-retry".parse().unwrap()
}

fn id(session: &str) -> SessionId {
    SessionId::from(session)
}

fn session(name: &str) -> Tab {
    Tab::Session(id(name))
}

fn kept(name: &str) -> PaneTab {
    PaneTab::Session { id: id(name) }
}

fn pane(number: u64, tabs: &[&str]) -> PaneTree {
    PaneTree::Pane(Pane {
        id: PaneId(number),
        tabs: tabs.iter().map(|it| kept(it)).collect(),
    })
}

fn across(number: u64, first: PaneTree, second: PaneTree) -> PaneTree {
    PaneTree::Split(Box::new(Split {
        id: SplitId(number),
        direction: Direction::Across,
        share: 500_000,
        first,
        second,
    }))
}

fn layout(root: PaneTree) -> WorkspaceLayout {
    WorkspaceLayout {
        workspace: address(),
        root,
        closed: BTreeSet::new(),
    }
}

fn snapshot(layouts: Vec<WorkspaceLayout>) -> ShellInput {
    ShellInput::Layouts(StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::INITIAL,
        state: LayoutList {
            layouts,
            not_read: None,
        },
    }))
}

/// The daemon says that the layout is `layout` since its change number `revision`.
fn says(revision: u64, layout: WorkspaceLayout) -> ShellInput {
    ShellInput::Layouts(StreamMessage::Change(Change {
        revision: Revision::new(revision),
        change: LayoutChange::LayoutChanged { layout },
    }))
}

/// The answer to a change that made the layout `layout`, as the change number `revision` of all.
fn made(revision: u64, layout: WorkspaceLayout) -> ShellInput {
    answers(LayoutAnswer::Changed(LaidOut {
        run: RunId::from_random_bits(1),
        revision: Revision::new(revision),
        layout,
    }))
}

fn answers(answer: LayoutAnswer) -> ShellInput {
    ShellInput::LayoutAnswered {
        workspace: address(),
        answer,
    }
}

fn told(shell: &mut Shell, input: ShellInput) -> Vec<TabsEvent> {
    let effects = shell.handle(input, now()).into_iter();
    effects
        .map(|effect| match effect {
            ShellEffect::Tell(event) => event,
            effect => panic!("the tabs ask nothing else of the app: {effect:?}"),
        })
        .collect()
}

fn open(shell: &mut Shell, sessions: &[&str]) -> Vec<TabsEvent> {
    open_at(shell, Some(address()), sessions)
}

/// Opens the workspace at `address`, or a worktree that nobody adopted, always at the same row.
fn open_at(
    shell: &mut Shell,
    address: Option<WorkspaceAddress>,
    sessions: &[&str],
) -> Vec<TabsEvent> {
    let row = RowId::new("one");
    let named = |name: &&str| SessionName {
        id: id(name),
        name: (*name).to_owned(),
    };
    let open = Some(OpenWorkspace {
        row: row.clone(),
        address,
        name: "one".to_owned(),
        kind: WorkspaceKind::Workspace,
        sessions: sessions.iter().map(named).collect(),
        has_changes: true,
        directory: Some("/work/one".to_owned()),
    });
    let sessions_at = sessions.iter().map(|it| (id(it), row.clone())).collect();
    told(shell, ShellInput::Opened { open, sessions_at })
}

/// A window of [`ROOM`] on a workspace with these sessions, laid out as `root` says.
fn with(sessions: &[&str], root: PaneTree) -> Shell {
    let mut shell = Shell::new();
    told(&mut shell, ShellInput::Resized(ROOM));
    told(&mut shell, snapshot(vec![layout(root)]));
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

/// The one change that `events` ask of the daemon.
fn asked(events: &[TabsEvent]) -> LayoutRequest {
    let mut asked = events.iter().filter_map(|event| match event {
        TabsEvent::LayoutAsked(request) => Some(request),
        _ => None,
    });
    let one = asked.next().expect("a change is asked").clone();
    assert_eq!(asked.next(), None, "one at a time");
    one
}

fn asks_nothing(events: &[TabsEvent]) -> bool {
    !events
        .iter()
        .any(|event| matches!(event, TabsEvent::LayoutAsked(_)))
}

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

/// What is drawn, with the names of the panes and the lines.
type Drawn = (
    String,
    Vec<(komrade_hq_shell::PaneId, PanePlace)>,
    Vec<LineId>,
);

fn drawn(shell: &Shell) -> Drawn {
    let shown = shell.tabs();
    let places = shown.panes.iter().map(|pane| (pane.id, pane.place));
    let lines = shown.lines.iter().map(|line| line.id);
    (panes(shell), places.collect(), lines.collect())
}

#[test]
fn the_tabs_wait_for_the_kept_layout_and_say_so_after_a_moment() {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Resized(ROOM), now());

    let events = open(&mut shell, &["a", "b"]);
    let nothing_in_sight = TabsEvent::InSight {
        row: Some(RowId::new("one")),
        tabs: Vec::new(),
        at: None,
        opened: Vec::new(),
    };
    assert_eq!(events, [nothing_in_sight], "no terminal is attached to");
    assert_eq!(shell.tabs().loading, Loading::Quietly);
    assert!(shell.new_tab_offers().is_empty());
    let go = ShellCommand::Tabs(TabCommand::GoToSession);
    assert_eq!(run(&mut shell, go), []);

    let later = now() + LOADS_QUIETLY_FOR;
    assert_eq!(shell.wakes_at(), Some(later));
    shell.handle(ShellInput::TimePassed, later);
    assert_eq!(shell.tabs().loading, Loading::Aloud);
    assert_eq!(shell.wakes_at(), None);

    let split = layout(across(3, pane(1, &["b"]), pane(2, &["a"])));
    let events = told(&mut shell, snapshot(vec![split]));
    let both_in_sight = TabsEvent::InSight {
        row: Some(RowId::new("one")),
        tabs: vec![session("b"), session("a")],
        at: Some(session("b")),
        opened: Vec::new(),
    };
    assert_eq!(events, [both_in_sight]);
    assert_eq!(shell.tabs().loading, Loading::Done);
    assert_eq!(panes(&shell), "*[b] | [a]");
}

#[test]
fn a_daemon_that_keeps_no_layouts_leaves_them_to_the_window() {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Resized(ROOM), now());
    open(&mut shell, &["a", "b"]);
    let refused = |refusal| ShellInput::Refused {
        stream: Stream::Layouts,
        refusal,
    };
    assert_eq!(told(&mut shell, refused(Refusal::Unreachable)), []);
    assert_eq!(shell.tabs().loading, Loading::Quietly, "it may come still");

    told(&mut shell, refused(Refusal::NotServed));
    assert_eq!(panes(&shell), "*[a] b");
    assert!(asks_nothing(&press(&mut shell, "cmd-shift-right")));
    assert_eq!(panes(&shell), "[b] | *[a]");
}

#[test]
fn a_change_shows_at_once_and_nothing_jumps_whichever_says_first_that_it_is_kept() {
    let after = || layout(across(3, pane(1, &["b"]), pane(2, &["a"])));
    for order in [
        [made(1, after()), says(1, after())],
        [says(1, after()), made(1, after())],
    ] {
        let mut shell = with(&["a", "b"], pane(1, &["a", "b"]));

        let events = press(&mut shell, "cmd-shift-right");
        let LayoutRequest::Place(place) = asked(&events) else {
            panic!("a tab is placed: {events:?}");
        };
        assert_eq!(place.workspace, address());
        assert_eq!(place.sessions, [id("a"), id("b")]);
        assert_eq!(place.tab, kept("a"));
        let beside = TabPlace::Beside {
            pane: PaneId(1),
            way: Way::Right,
        };
        assert_eq!(place.at, beside);
        let before = drawn(&shell);
        assert_eq!(before.0, "[b] | *[a]");

        for input in order {
            assert_eq!(told(&mut shell, input), []);
            assert_eq!(drawn(&shell), before);
        }
        // Now that the daemon has it, the pane and the line have its numbers.
        let line = shell.tabs().lines[0].id;
        let events = run(&mut shell, ShellCommand::Drag(DragCommand::Halve(line)));
        let LayoutRequest::Share(share) = asked(&events) else {
            panic!("a line moves: {events:?}");
        };
        assert_eq!((share.split, share.share), (SplitId(3), 500_000));
    }
}

#[test]
fn what_the_stream_says_from_before_the_answer_does_not_show() {
    let mut shell = with(&["a", "b", "c"], pane(1, &["a", "b", "c"]));
    press(&mut shell, "cmd-w");
    assert_eq!(panes(&shell), "*[b] c");
    let closed = |root| WorkspaceLayout {
        closed: [id("a")].into(),
        ..layout(root)
    };
    // Somebody moved c before that, and I hear of it after the answer.
    let answer = closed(pane(1, &["c", "b"]));
    told(&mut shell, made(2, answer.clone()));
    assert_eq!(panes(&shell), "*c [b]");
    assert_eq!(
        told(&mut shell, says(1, layout(pane(1, &["c", "a", "b"])))),
        []
    );
    assert_eq!(panes(&shell), "*c [b]");
    told(&mut shell, says(2, answer));
    assert_eq!(panes(&shell), "*c [b]");
    told(&mut shell, says(3, closed(pane(1, &["b", "c"]))));
    assert_eq!(panes(&shell), "*[b] c", "it is the newest again");
    told(&mut shell, says(2, layout(pane(1, &["a"]))));
    assert_eq!(panes(&shell), "*[b] c", "an older one is left out");
}

#[test]
fn a_second_change_waits_for_the_first_and_names_the_pane_that_the_daemon_made() {
    let mut shell = with(&["a", "b"], pane(1, &["a", "b"]));
    asked(&press(&mut shell, "cmd-shift-right"));
    let events = press(&mut shell, "cmd-shift-d");
    assert!(asks_nothing(&events));
    assert_eq!(panes(&shell), "[b] | *a [Changes]");

    let split = layout(across(8, pane(1, &["b"]), pane(7, &["a"])));
    let events = told(&mut shell, made(1, split));
    let LayoutRequest::Place(place) = asked(&events) else {
        panic!("Changes is placed: {events:?}");
    };
    assert_eq!(place.tab, PaneTab::Changes);
    let into = TabPlace::In {
        pane: PaneId(7),
        before: None,
    };
    assert_eq!(place.at, into);
    assert_eq!(panes(&shell), "[b] | *a [Changes]");
}

#[test]
fn a_change_that_the_daemon_refuses_is_undone_with_a_word_unless_the_session_ended() {
    let ended = ChangeLayoutError::SessionEnded { session: id("a") };
    let gone = ChangeLayoutError::UnknownPane { pane: PaneId(1) };
    let no_answer = Failure::NotKnown {
        reason: "no answer came".to_owned(),
    };
    for (answer, title) in [
        (LayoutAnswer::Refused(ended), None),
        (
            LayoutAnswer::Refused(gone),
            Some("The tabs of platform/fix-retry are not kept as you left them"),
        ),
        (
            LayoutAnswer::Failed(no_answer),
            Some(
                "It is not known whether the tabs of platform/fix-retry are kept as you left them",
            ),
        ),
    ] {
        let mut shell = with(&["a", "b"], pane(1, &["a", "b"]));
        press(&mut shell, "cmd-shift-right");
        told(&mut shell, answers(answer));
        assert_eq!(panes(&shell), "*[a] b");
        let toasts = shell.toasts().iter().map(|it| it.toast.title.as_str());
        assert_eq!(toasts.collect::<Vec<_>>(), Vec::from_iter(title));
    }
}

#[test]
fn what_another_window_does_shows_and_i_stay_at_my_tab() {
    let mut shell = with(&["a", "b", "c"], pane(1, &["a", "b", "c"]));
    let moved = layout(across(3, pane(1, &["b", "c"]), pane(2, &["a"])));
    told(&mut shell, says(1, moved.clone()));
    assert_eq!(panes(&shell), "[b] c | *[a]");

    let closed = WorkspaceLayout {
        closed: [id("b")].into(),
        ..layout(across(3, pane(1, &["c"]), pane(2, &["a"])))
    };
    let events = told(&mut shell, says(2, closed));
    assert_eq!(events[0], TabsEvent::SessionLeft(id("b")));
    assert_eq!(panes(&shell), "[c] | *[a]");
    assert_eq!(shell.tabs().without_a_tab[0].id, id("b"));

    // The daemon was away, and this is what it has now.
    told(&mut shell, snapshot(vec![moved]));
    assert_eq!(panes(&shell), "b [c] | *[a]");
    let removed = LayoutChange::LayoutRemoved {
        workspace: address(),
    };
    let removed = StreamMessage::Change(Change {
        revision: Revision::new(9),
        change: removed,
    });
    told(&mut shell, ShellInput::Layouts(removed));
    assert_eq!(panes(&shell), "*[a] b c");
}

#[test]
fn a_tab_that_i_hold_lands_in_what_is_there_when_i_let_go_of_it() {
    let split = across(3, pane(1, &["a", "b"]), pane(2, &["c"]));
    let mut shell = with(&["a", "b", "c"], split);
    let hold = DragCommand::Tab {
        row: RowId::new("one"),
        tab: session("b"),
        at: Pointer { x: 500, y: 400 },
        tabs: Vec::new(),
    };
    assert_eq!(run(&mut shell, ShellCommand::Drag(hold)), []);
    assert_ne!(shell.tabs().dragged.expect("it is held").lands_at, None);

    // The pane under the mouse is the only one now, and has it already.
    told(&mut shell, says(1, layout(pane(1, &["a", "b", "c"]))));
    assert_eq!(shell.tabs().dragged.expect("it is held").lands_at, None);
    let drop = ShellCommand::Drag(DragCommand::Drop);
    assert_eq!(run(&mut shell, drop), []);
    assert_eq!(panes(&shell), "*[a] b c");
}

#[test]
fn a_line_is_asked_once_when_i_let_go_of_it() {
    let split = || across(3, pane(1, &["a"]), pane(2, &["b"]));
    let mut shell = with(&["a", "b"], split());
    let widths = |shell: &Shell| -> Vec<u32> {
        let panes = shell.tabs().panes;
        panes.iter().map(|pane| pane.place.width).collect()
    };
    let line = shell.tabs().lines[0].id;
    let drag_to = |shell: &mut Shell, x| {
        let at = Pointer { x, y: 100 };
        run(shell, ShellCommand::Drag(DragCommand::Line { line, at }))
    };
    for x in [380, 360] {
        assert_eq!(drag_to(&mut shell, x), []);
    }
    let elsewhere = says(1, layout(split()));
    assert_eq!(told(&mut shell, elsewhere), []);
    assert_eq!(widths(&shell), [360, 540], "I hold it still");

    let events = run(&mut shell, ShellCommand::Drag(DragCommand::Drop));
    let LayoutRequest::Share(share) = asked(&events) else {
        panic!("a line moves: {events:?}");
    };
    assert_eq!((share.split, share.share), (SplitId(3), 400_000));
    assert_eq!(widths(&shell), [360, 540]);

    let mut shell = with(&["a", "b"], split());
    let line = shell.tabs().lines[0].id;
    let at = Pointer { x: 360, y: 100 };
    run(
        &mut shell,
        ShellCommand::Drag(DragCommand::Line { line, at }),
    );
    let let_go = run(&mut shell, ShellCommand::Drag(DragCommand::LetGo));
    assert_eq!(let_go, []);
    assert_eq!(widths(&shell), [450, 450], "it goes back");
}

fn ask_for(shell: &mut Shell, command: TabCommand) -> SessionStart {
    match run(shell, ShellCommand::Tabs(command)).as_slice() {
        [TabsEvent::StartAsked(start)] => start.clone(),
        other => panic!("a session is asked for, and nothing else: {other:?}"),
    }
}

fn started(shell: &mut Shell, start: SessionStart, name: &str) -> Vec<TabsEvent> {
    let answer = StartAnswer::Started(id(name));
    told(shell, ShellInput::StartAnswered { start, answer })
}

#[test]
fn a_session_that_i_start_is_drawn_once_it_is_known_whose_it_is_and_where_i_asked_for_it() {
    let split = || across(3, pane(1, &["a"]), pane(2, &["b"]));
    let mut shell = with(&["a", "b"], split());
    press(&mut shell, "alt-cmd-right");
    let start = ask_for(&mut shell, TabCommand::Start(NewSession::Shell));
    assert_eq!(open(&mut shell, &["a", "b", "c"]), []);
    assert_eq!(panes(&shell), "[a] | *[b]");
    assert!(shell.tabs().without_a_tab.is_empty());

    let LayoutRequest::Place(place) = asked(&started(&mut shell, start, "c")) else {
        panic!("it is placed");
    };
    assert_eq!(place.tab, kept("c"));
    let into = TabPlace::In {
        pane: PaneId(2),
        before: None,
    };
    assert_eq!(place.at, into);
    assert_eq!(panes(&shell), "[a] | *b [c]");

    // I went to another pane meanwhile: it comes where I asked for it, and stays behind.
    let mut shell = with(&["a", "b"], split());
    press(&mut shell, "alt-cmd-right");
    let start = ask_for(&mut shell, TabCommand::Start(NewSession::Shell));
    press(&mut shell, "alt-cmd-left");
    asked(&started(&mut shell, start, "c"));
    open(&mut shell, &["a", "b", "c"]);
    assert_eq!(panes(&shell), "*[a] | [b] c");
}

#[test]
fn a_session_that_nobody_placed_is_where_every_window_shows_it() {
    let roots = [
        pane(1, &[]),
        pane(1, &["gone"]),
        across(3, pane(1, &["gone"]), pane(2, &["b"])),
        across(3, pane(1, &["a"]), pane(2, &["b", "gone"])),
    ];
    let sessions = ["a", "b", "c", "closed"];
    for root in roots {
        let kept = WorkspaceLayout {
            closed: [id("closed")].into(),
            ..layout(root)
        };
        let mut settled = kept.clone();
        settled.settle(&sessions.map(id));
        let expected = settled.root.panes().into_iter().map(|pane| {
            let tabs = pane.tabs.iter().filter(|tab| **tab != self::kept("gone"));
            tabs.cloned().collect::<Vec<_>>()
        });
        let expected: Vec<_> = expected.filter(|tabs| !tabs.is_empty()).collect();

        let mut shell = Shell::new();
        told(&mut shell, ShellInput::Resized(ROOM));
        told(&mut shell, snapshot(vec![kept]));
        open(&mut shell, &sessions);
        let shown = shell.tabs();
        let shown = shown.panes.iter().map(|pane| {
            let tabs = pane.tabs.iter().map(|tab| match tab.tab {
                Tab::Session(id) => PaneTab::Session { id: id.clone() },
                Tab::Changes => PaneTab::Changes,
            });
            tabs.collect::<Vec<_>>()
        });
        assert_eq!(shown.collect::<Vec<_>>(), expected);
    }
}

#[test]
fn a_session_that_i_end_asks_for_no_other_layout() {
    let mut shell = with(&["a", "b"], pane(1, &["a", "b"]));
    let at = MenuAt::Button;
    let session = id("a");
    run(&mut shell, ShellCommand::OpenSessionMenu { session, at });
    run(&mut shell, ShellCommand::AskToEnd);
    run(&mut shell, ShellCommand::Menu(MenuCommand::Next));
    let events = press(&mut shell, "enter");
    assert!(matches!(events.last(), Some(TabsEvent::EndAsked(_))));
    assert!(asks_nothing(&events));
    assert_eq!(panes(&shell), "*[b]");
}

#[test]
fn what_i_left_in_front_is_in_front_again_and_a_tab_that_is_gone_is_passed_over() {
    let split = || layout(across(3, pane(1, &["a", "b"]), pane(2, &["c", "d"])));
    let left = InFront {
        workspace: address(),
        at: session("d"),
        shown: vec![session("b"), session("d")],
    };
    let mut shell = Shell::new().remembering(vec![left.clone()]);
    told(&mut shell, ShellInput::Resized(ROOM));
    told(&mut shell, snapshot(vec![split()]));
    open(&mut shell, &["a", "c", "d"]);
    assert_eq!(panes(&shell), "[a] | *c [d]", "b is not there yet");
    assert_eq!(shell.in_front(), None, "I went to none of them");
    open(&mut shell, &["a", "b", "c", "d"]);
    assert_eq!(panes(&shell), "a [b] | *c [d]");

    press(&mut shell, "cmd-1");
    assert_eq!(panes(&shell), "a [b] | *[c] d");
    let now_left = InFront {
        at: session("c"),
        shown: vec![session("b"), session("c")],
        ..left
    };
    assert_eq!(shell.in_front(), Some(now_left));
    // What others do does not put the old ones back.
    told(&mut shell, says(1, split()));
    assert_eq!(panes(&shell), "a [b] | *[c] d");
}

#[test]
fn layouts_that_the_daemon_could_not_read_are_said_until_it_could() {
    let mut shell = Shell::new();
    let list = LayoutList {
        layouts: Vec::new(),
        not_read: Some("the disk is full.".to_owned()),
    };
    let unread = StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::INITIAL,
        state: list,
    });
    told(&mut shell, ShellInput::Layouts(unread));
    open(&mut shell, &["a", "b"]);
    assert_eq!(panes(&shell), "*[a] b");
    let toast = &shell.toasts()[0].toast;
    assert_eq!(
        toast.reason,
        "the disk is full. It is tried again when you change something in the panes."
    );

    let read = StreamMessage::Change(Change {
        revision: Revision::new(1),
        change: LayoutChange::LayoutsRead {
            layouts: vec![layout(pane(4, &["b", "a"]))],
        },
    });
    told(&mut shell, ShellInput::Layouts(read));
    assert!(shell.toasts().is_empty());
    assert_eq!(panes(&shell), "*b [a]");
}

#[test]
fn a_session_that_the_daemon_dropped_has_no_tab_while_the_rows_still_have_it() {
    let split = || layout(across(3, pane(1, &["a"]), pane(2, &["b", "c"])));
    let without_b = || layout(across(3, pane(1, &["a"]), pane(2, &["c"])));
    let resync = |revision| {
        ShellInput::Layouts(StreamMessage::Resync(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::new(revision),
            state: LayoutList {
                layouts: vec![without_b()],
                not_read: None,
            },
        }))
    };
    for says_so in [says(1, without_b()), resync(1)] {
        let mut shell = with(&["a", "b", "c"], split().root);
        press(&mut shell, "alt-cmd-right");
        assert_eq!(panes(&shell), "[a] | *[b] c");

        let events = told(&mut shell, says_so);
        assert!(events.contains(&TabsEvent::SessionLeft(id("b"))));
        assert_eq!(panes(&shell), "[a] | *[c]");
        assert!(shell.tabs().without_a_tab.is_empty());
        assert_eq!(shell.focus(), Focus::Commands, "I did not go to c");
        open(&mut shell, &["a", "c"]);
        assert_eq!(panes(&shell), "[a] | *[c]");
    }

    // One whose tab was closed counts too, and an answer says so as the stream does.
    let mut shell = Shell::new();
    told(&mut shell, ShellInput::Resized(ROOM));
    let closed = WorkspaceLayout {
        closed: [id("b")].into(),
        ..layout(pane(1, &["a", "c"]))
    };
    told(&mut shell, snapshot(vec![closed]));
    open(&mut shell, &["a", "b", "c"]);
    press(&mut shell, "cmd-shift-right");
    let after = layout(across(3, pane(1, &["c"]), pane(2, &["a"])));
    told(&mut shell, made(2, after));
    assert_eq!(panes(&shell), "[c] | *[a]");
    assert!(shell.tabs().without_a_tab.is_empty());

    // Another run may have forgotten what was done last: that says nothing of a session.
    let forgot = StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(2),
        revision: Revision::INITIAL,
        state: LayoutList {
            layouts: vec![layout(pane(1, &["a"]))],
            not_read: None,
        },
    });
    told(&mut shell, ShellInput::Layouts(forgot));
    assert_eq!(panes(&shell), "*[a] c");
}

#[test]
fn a_worktree_that_is_adopted_while_i_type_in_it_keeps_its_tab_in_front_with_the_keys() {
    let mut shell = Shell::new();
    told(&mut shell, ShellInput::Resized(ROOM));
    told(&mut shell, snapshot(Vec::new()));
    open_at(&mut shell, None, &["a", "b", "c"]);
    press(&mut shell, "cmd-2");
    assert_eq!(shell.focus(), Focus::Session);
    let start = ask_for(&mut shell, TabCommand::Start(NewSession::Shell));

    assert_eq!(open(&mut shell, &["a", "b", "c"]), []);
    assert_eq!(panes(&shell), "*a [b] c");
    assert_eq!(shell.focus(), Focus::Session);
    // The session that I asked for before is still placed where I am.
    let LayoutRequest::Place(place) = asked(&started(&mut shell, start, "d")) else {
        panic!("it is placed");
    };
    assert_eq!((place.workspace, place.tab), (address(), kept("d")));
    open(&mut shell, &["a", "b", "c", "d"]);
    assert_eq!(panes(&shell), "*a b c [d]");
}

#[test]
fn a_tab_in_front_that_the_daemon_has_none_for_is_placed_when_its_worktree_is_adopted() {
    let mut shell = Shell::new();
    told(&mut shell, ShellInput::Resized(ROOM));
    told(&mut shell, snapshot(Vec::new()));
    open_at(&mut shell, None, &["a"]);
    press(&mut shell, "cmd-shift-d");
    assert_eq!(panes(&shell), "*a [Changes]");

    let events = open(&mut shell, &["a"]);
    assert_eq!(events.len(), 1, "no terminal is let go of: {events:?}");
    let LayoutRequest::Place(place) = asked(&events) else {
        panic!("Changes is placed: {events:?}");
    };
    assert_eq!(place.tab, PaneTab::Changes);
    assert_eq!(panes(&shell), "*a [Changes]");
    assert_eq!(shell.focus(), Focus::Tab);
}

#[test]
fn a_worktree_that_is_adopted_before_the_layouts_are_there_stays_drawn_until_they_are() {
    let mut shell = Shell::new();
    told(&mut shell, ShellInput::Resized(ROOM));
    open_at(&mut shell, None, &["a", "b"]);
    press(&mut shell, "cmd-2");
    assert_eq!(open(&mut shell, &["a", "b"]), []);
    assert_eq!(shell.tabs().loading, Loading::Done);
    assert_eq!(panes(&shell), "*a [b]");

    let kept = layout(across(3, pane(1, &["b"]), pane(2, &["a"])));
    told(&mut shell, snapshot(vec![kept]));
    assert_eq!(panes(&shell), "*[b] | [a]");
    assert_eq!(shell.focus(), Focus::Session);
}

#[test]
fn what_i_go_to_before_the_layouts_are_there_comes_to_the_front_with_them() {
    let kept = || snapshot(vec![layout(pane(1, &["a", "b"]))]);
    let goes = [
        ShellInput::SessionComes(id("b")),
        ShellInput::Command(ShellCommand::Tabs(TabCommand::GoTo(session("b")))),
    ];
    for go in goes {
        let mut shell = Shell::new();
        told(&mut shell, ShellInput::Resized(ROOM));
        open(&mut shell, &["a", "b"]);
        assert_eq!(told(&mut shell, go.clone()), []);
        assert_eq!(shell.focus(), Focus::Commands, "there is no tab yet");
        told(&mut shell, kept());
        assert_eq!(panes(&shell), "*a [b]");
        assert_eq!(shell.focus(), Focus::Session);

        // I went back to the list before they came.
        let mut shell = Shell::new();
        told(&mut shell, ShellInput::Resized(ROOM));
        open(&mut shell, &["a", "b"]);
        told(&mut shell, go);
        told(&mut shell, ShellInput::WentToTheList);
        told(&mut shell, kept());
        assert_eq!(panes(&shell), "*[a] b");
        assert_eq!(shell.focus(), Focus::Commands);
    }
}

#[test]
fn an_older_resync_undoes_no_newer_answer_and_a_change_of_the_new_pane_is_asked_still() {
    let resync = |revision, tree| {
        ShellInput::Layouts(StreamMessage::Resync(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::new(revision),
            state: LayoutList {
                layouts: vec![layout(tree)],
                not_read: None,
            },
        }))
    };
    let mut shell = with(&["a", "b"], pane(1, &["a", "b"]));
    press(&mut shell, "cmd-shift-right");
    let split = || across(8, pane(1, &["b"]), pane(7, &["a"]));
    told(&mut shell, made(5, layout(split())));
    let before = drawn(&shell);

    assert_eq!(told(&mut shell, resync(3, pane(1, &["a", "b"]))), []);
    assert_eq!(drawn(&shell), before);
    let events = press(&mut shell, "cmd-shift-d");
    let LayoutRequest::Place(place) = asked(&events) else {
        panic!("Changes is placed: {events:?}");
    };
    let into = TabPlace::In {
        pane: PaneId(7),
        before: None,
    };
    assert_eq!(place.at, into);

    let mut shell = with(&["a", "b"], pane(1, &["a", "b"]));
    press(&mut shell, "cmd-shift-right");
    told(&mut shell, made(5, layout(split())));
    told(&mut shell, resync(5, pane(1, &["a", "b"])));
    assert_eq!(panes(&shell), "*[a] b", "that one is as new");
}
