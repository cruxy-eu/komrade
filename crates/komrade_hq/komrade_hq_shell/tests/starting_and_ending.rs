//! Starting a shell, the menu of a session, and ending one, with where the front and the keys go.

use std::collections::BTreeMap;

use komrade_hq_shell::{
    EndsWithIt, Failure, Focus, MenuAt, MenuCommand, MenuLine, NewSession, OpenWorkspace, Over,
    Page, RowId, Screen, SessionName, SessionStart, Shell, ShellCommand, ShellConfig, ShellEffect,
    ShellInput, StartAnswer, StartedBy, TOLD_FOR, Tab, TabCommand, TabsEvent, Timestamp, TypedIn,
    WorkspaceKind,
};
use komrade_kernel::SessionId;

fn now() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn named(id: &str) -> SessionName {
    SessionName {
        id: SessionId::from(id),
        name: format!("the {id}"),
        started_by: StartedBy::Komrade,
    }
}

fn not_done<T>(reason: &str) -> Result<T, Failure> {
    let reason = reason.to_owned();
    Err(Failure::NotDone { reason })
}

fn no_answer() -> Failure {
    let reason = "no answer came".to_owned();
    Failure::NotKnown { reason }
}

fn not_known<T>() -> Result<T, Failure> {
    Err(no_answer())
}

fn workspace(sessions: &[&str]) -> OpenWorkspace {
    OpenWorkspace {
        row: RowId::new("one"),
        address: None,
        name: "one".to_owned(),
        kind: WorkspaceKind::Workspace,
        sessions: sessions.iter().map(|id| named(id)).collect(),
        has_changes: true,
        directory: Some("/work/one".to_owned()),
    }
}

fn open(shell: &mut Shell, workspace: OpenWorkspace) -> Vec<ShellEffect> {
    let at = |it: &SessionName| (it.id.clone(), workspace.row.clone());
    let sessions_at: BTreeMap<_, _> = workspace.sessions.iter().map(at).collect();
    let open = Some(workspace);
    shell.handle(ShellInput::Opened { open, sessions_at }, now())
}

fn with(sessions: &[&str]) -> Shell {
    let mut shell = Shell::new();
    open(&mut shell, workspace(sessions));
    shell
}

fn run(shell: &mut Shell, command: ShellCommand) -> Vec<TabsEvent> {
    let effects = shell.handle(ShellInput::Command(command), now());
    let told = effects.into_iter().map(|effect| match effect {
        ShellEffect::Tell(event) => event,
        other => panic!("nothing else is asked: {other:?}"),
    });
    told.collect()
}

fn press(shell: &mut Shell, key: &str) -> Vec<TabsEvent> {
    let command = shell.command_for(key).expect("the key runs a command");
    run(shell, command)
}

fn tabs(shell: &Shell) -> String {
    let shown = shell.tabs();
    let tabs = &shown.mine().expect("there is a pane").tabs;
    let names = tabs.iter().map(|tab| match tab.in_front {
        true => format!("[{}]", tab.name),
        false => tab.name.to_owned(),
    });
    names.collect::<Vec<_>>().join(" ")
}

fn menu(shell: &Shell) -> Vec<String> {
    let menu = shell.session_menu().expect("the menu is open");
    let lines = menu.lines.into_iter().enumerate();
    lines
        .map(|(at, line)| match at == menu.at {
            true => format!("> {}", line.title),
            false => line.title,
        })
        .collect()
}

/// Asks for a plain shell, and returns what is to be started.
fn ask_for_a_shell(shell: &mut Shell) -> SessionStart {
    let events = run(
        shell,
        ShellCommand::Tabs(TabCommand::Start(NewSession::Shell)),
    );
    match events.as_slice() {
        [TabsEvent::StartAsked(start)] => start.clone(),
        other => panic!("a shell is asked for, and nothing else: {other:?}"),
    }
}

fn started(shell: &mut Shell, start: SessionStart, session: &str) {
    let answer = StartAnswer::Started(SessionId::from(session));
    shell.handle(ShellInput::StartAnswered { start, answer }, now());
}

#[test]
fn a_shell_that_i_start_comes_to_the_front_with_the_keys_whichever_says_so_first() {
    let mut shell = with(&["a"]);
    let start = ask_for_a_shell(&mut shell);
    assert_eq!(start.workspace, "one");
    assert_eq!(start.directory, "/work/one");
    assert_eq!(shell.focus(), Focus::Commands);
    started(&mut shell, start, "b");
    assert_eq!(tabs(&shell), "[the a]");
    open(&mut shell, workspace(&["a", "b"]));
    assert_eq!(tabs(&shell), "the a [the b]");
    assert_eq!(shell.focus(), Focus::Session);

    let start = ask_for_a_shell(&mut shell);
    open(&mut shell, workspace(&["a", "b", "c"]));
    assert_eq!(
        tabs(&shell),
        "the a [the b]",
        "it may be the one I wait for"
    );
    started(&mut shell, start, "c");
    assert_eq!(tabs(&shell), "the a the b [the c]");
}

#[test]
fn a_shell_stays_behind_once_i_went_elsewhere() {
    let elsewhere = [
        ShellInput::WentToTheList,
        ShellInput::Focused(Focus::Text),
        ShellInput::Focused(Focus::TextInPlace),
        ShellInput::Typed(TypedIn::TheSession),
        ShellInput::Typed(TypedIn::AField),
        ShellInput::Command(ShellCommand::Tabs(TabCommand::Enter)),
    ];
    for input in elsewhere {
        let mut shell = with(&["a"]);
        let start = ask_for_a_shell(&mut shell);
        shell.handle(input.clone(), now());
        let focus = shell.focus();
        started(&mut shell, start, "b");
        open(&mut shell, workspace(&["a", "b"]));
        assert_eq!(tabs(&shell), "[the a] the b", "{input:?}");
        assert_eq!(shell.focus(), focus, "{input:?}");
    }

    // Of two that I ask for, in two workspaces, the last one comes to the front.
    let mut shell = with(&["a"]);
    let first = ask_for_a_shell(&mut shell);
    let another = |sessions: &[&str]| OpenWorkspace {
        row: RowId::new("two"),
        ..workspace(sessions)
    };
    open(&mut shell, another(&["b"]));
    let second = ask_for_a_shell(&mut shell);
    started(&mut shell, second, "d");
    started(&mut shell, first, "c");
    open(&mut shell, another(&["b", "d"]));
    assert_eq!(tabs(&shell), "the b [the d]");
}

#[test]
fn a_workspace_starts_one_shell_at_a_time_and_offers_none_until_that_is_answered() {
    let offers_one = |shell: &Shell| {
        let offers = shell.new_tab_offers();
        let is_there = offers.iter().any(|it| it.title == "Plain shell");
        assert_eq!(is_there, shell.tabs().can_start_a_session);
        is_there
    };
    let mut shell = with(&["a"]);
    assert!(offers_one(&shell));
    let start = ask_for_a_shell(&mut shell);
    assert!(!offers_one(&shell));
    let again = ShellCommand::Tabs(TabCommand::Start(NewSession::Shell));
    assert_eq!(run(&mut shell, again), []);

    // It is about that workspace alone, also when I come back to it.
    let another = OpenWorkspace {
        row: RowId::new("two"),
        ..workspace(&[])
    };
    open(&mut shell, another);
    assert!(offers_one(&shell));
    open(&mut shell, workspace(&["a"]));
    assert!(!offers_one(&shell));

    // Asking again did not make me lose the first one.
    started(&mut shell, start, "b");
    assert!(offers_one(&shell));
    open(&mut shell, workspace(&["a", "b"]));
    assert_eq!(tabs(&shell), "the a [the b]");
}

#[test]
fn a_shell_without_an_answer_is_said_to_be_unknown_unless_its_workspace_has_another_session() {
    let mut shell = with(&["a"]);
    let start = ask_for_a_shell(&mut shell);
    let answer = StartAnswer::Failed(no_answer());
    shell.handle(ShellInput::StartAnswered { start, answer }, now());
    let toast = &shell.toasts()[0].toast;
    assert_eq!(
        toast.title,
        "It is not known whether a shell started in one"
    );
    assert_eq!(
        toast.reason,
        "no answer came. Look at its sessions before you start another one."
    );
    assert!(shell.tabs().can_start_a_session);

    let mut shell = with(&["a"]);
    let start = ask_for_a_shell(&mut shell);
    open(&mut shell, workspace(&["a", "b"]));
    let answer = StartAnswer::Failed(no_answer());
    shell.handle(ShellInput::StartAnswered { start, answer }, now());
    assert!(shell.toasts().is_empty(), "its tab says it");
}

#[test]
fn a_claude_without_an_answer_is_said_to_be_unknown_though_its_session_is_there() {
    let mut shell = with(&["a"]);
    let claude = ShellCommand::Tabs(TabCommand::Start(NewSession::Claude));
    let events = run(&mut shell, claude);
    let [TabsEvent::StartAsked(start)] = events.as_slice() else {
        panic!("Claude is asked for, and nothing else: {events:?}");
    };
    let start = start.clone();
    open(&mut shell, workspace(&["a", "b"]));
    let answer = StartAnswer::Failed(no_answer());
    shell.handle(ShellInput::StartAnswered { start, answer }, now());
    let titles: Vec<_> = shell
        .toasts()
        .iter()
        .map(|it| it.toast.title.clone())
        .collect();
    assert_eq!(titles, ["It is not known whether Claude started in one"]);
}

#[test]
fn a_session_whose_agent_did_not_start_comes_all_the_same_and_a_toast_says_how_i_start_it() {
    let mut shell = with(&["a"]);
    let claude = ShellCommand::Tabs(TabCommand::Start(NewSession::Claude));
    let events = run(&mut shell, claude);
    let [TabsEvent::StartAsked(start)] = events.as_slice() else {
        panic!("Claude is asked for, and nothing else: {events:?}");
    };
    let again = ShellCommand::Tabs(TabCommand::Start(NewSession::Claude));
    assert_eq!(run(&mut shell, again), [], "one is starting");
    assert_eq!(start.runs, NewSession::Claude);
    let start = start.clone();
    let answer = StartAnswer::WithoutItsAgent {
        session: SessionId::from("b"),
        reason: "`claude` is not there.".to_owned(),
    };
    shell.handle(ShellInput::StartAnswered { start, answer }, now());
    open(&mut shell, workspace(&["a", "b"]));
    assert_eq!(tabs(&shell), "the a [the b]");
    let toast = &shell.toasts()[0].toast;
    assert_eq!(toast.title, "Claude did not start in one");
    assert_eq!(
        toast.reason,
        "`claude` is not there. Its session is there with a plain shell. Start it with \
         `komrade agent claude \"<what it is to do>\"` in its terminal."
    );
}

#[test]
fn a_shell_that_does_not_start_is_said_and_a_pull_request_alone_starts_none() {
    let mut shell = with(&[]);
    let start = ask_for_a_shell(&mut shell);
    let reason = "the directory is gone".to_owned();
    let answer = StartAnswer::Failed(Failure::NotDone { reason });
    shell.handle(ShellInput::StartAnswered { start, answer }, now());
    let toast = &shell.toasts()[0].toast;
    assert_eq!(toast.title, "A shell did not start in one");
    assert_eq!(toast.reason, "the directory is gone");

    let alone = OpenWorkspace {
        kind: WorkspaceKind::PullRequestAlone,
        ..workspace(&[])
    };
    open(&mut shell, alone);
    let start = ShellCommand::Tabs(TabCommand::Start(NewSession::Shell));
    assert_eq!(run(&mut shell, start), []);
    assert!(shell.new_tab_offers().is_empty());
}

#[test]
fn the_plus_offers_the_sessions_without_a_tab_a_shell_and_changes() {
    let mut shell = Shell::new();
    let mut open_one = workspace(&["a", "b"]);
    for session in &mut open_one.sessions {
        session.started_by = StartedBy::NotKnown;
    }
    open(&mut shell, open_one);
    press(&mut shell, "t");
    press(&mut shell, "cmd-w");
    let offers = shell.new_tab_offers();
    let lines: Vec<_> = offers
        .iter()
        .map(|it| (it.under, it.title.as_str()))
        .collect();
    assert_eq!(
        lines,
        [
            ("Runs without a tab", "the a"),
            ("New session", "Claude"),
            ("New session", "Plain shell"),
            ("Open", "Changes"),
        ]
    );

    press(&mut shell, "cmd-t");
    let is_open_on = |shell: &Shell, page: Page| match shell.over() {
        Over::Palette(palette) => *palette.page() == page,
        _ => false,
    };
    assert!(is_open_on(&shell, Page::NEW_TAB));
    press(&mut shell, "cmd-k");
    assert!(is_open_on(&shell, Page::EVERYTHING));
    run(&mut shell, ShellCommand::Open(Page::NEW_TAB));
    press(&mut shell, "cmd-t");
    assert_eq!(shell.over(), &Over::Nothing, "its key closes it");
    assert_eq!(shell.focus(), Focus::Session);
}

#[test]
fn the_menu_of_a_session_goes_to_it_and_asks_before_it_ends_it() {
    let mut shell = with(&["a", "b"]);
    let at = MenuAt::Pointer { x: 400, y: 20 };
    let session = SessionId::from("b");
    run(&mut shell, ShellCommand::OpenSessionMenu { session, at });
    assert_eq!(tabs(&shell), "the a [the b]");
    assert_eq!(shell.focus(), Focus::Menu);
    assert_eq!(
        menu(&shell),
        [
            "> Open in my terminal",
            "Move the tab right",
            "End the session…"
        ]
    );

    press(&mut shell, "up");
    assert_eq!(press(&mut shell, "enter"), [], "it only asks");
    let view = shell.session_menu().unwrap();
    assert_eq!(
        view.asks.as_deref(),
        Some("End the b? What runs in it stops.")
    );
    assert_eq!(view.opened, at);
    assert_eq!(menu(&shell), ["> End the b", "Keep it running"]);
    press(&mut shell, "escape");
    assert_eq!(shell.session_menu(), None);
    assert_eq!(tabs(&shell), "the a [the b]");
    assert_eq!(shell.focus(), Focus::Session);
}

/// Ends the session in front, by its question.
fn end(shell: &mut Shell) -> Vec<TabsEvent> {
    run(shell, ShellCommand::AskToEnd);
    press(shell, "enter")
}

fn closes(shell: &mut Shell, id: &str, ends: EndsWithIt) -> Vec<TabsEvent> {
    closes_at(shell, id, ends, now())
}

fn closes_at(shell: &mut Shell, id: &str, ends: EndsWithIt, at: Timestamp) -> Vec<TabsEvent> {
    let session = named(id);
    let effects = shell.handle(ShellInput::Closes { session, ends }, at);
    let told = effects.into_iter().filter_map(|effect| match effect {
        ShellEffect::Tell(event) => Some(event),
        _ => None,
    });
    told.collect()
}

#[test]
fn a_session_with_only_a_prompt_ends_as_i_close_its_tab() {
    let mut shell = with(&["a", "b"]);
    press(&mut shell, "t");
    assert_eq!(
        press(&mut shell, "cmd-w"),
        [TabsEvent::CloseAsked(named("a"))]
    );
    assert_eq!(press(&mut shell, "cmd-w"), [], "it is asked once");
    assert_eq!(tabs(&shell), "[the a] the b", "nothing is known yet");

    let events = closes(&mut shell, "a", EndsWithIt::Nothing);
    assert_eq!(events.last(), Some(&TabsEvent::EndAsked(named("a"))));
    assert_eq!(tabs(&shell), "[the b]");
    assert_eq!(shell.focus(), Focus::Session);
    assert!(shell.tabs().without_a_tab.is_empty(), "it is gone");
}

#[test]
fn a_program_in_it_is_asked_about_first_and_so_is_what_nobody_knows() {
    for ends in [EndsWithIt::AProgram, EndsWithIt::NotKnown] {
        let asks = |shell: &mut Shell| {
            press(shell, "cmd-w");
            assert_eq!(closes(shell, "a", ends), []);
            let view = shell.session_menu().expect("it asks");
            let question = "End the a? What runs in it stops.";
            assert_eq!(view.asks.as_deref(), Some(question));
            assert!(shell.keys_rest(now()), "what I typed on is no answer");
        };
        let mut shell = with(&["a", "b"]);
        press(&mut shell, "t");
        asks(&mut shell);
        assert_eq!(press(&mut shell, "escape"), []);
        assert_eq!(tabs(&shell), "[the a] the b");
        assert_eq!(shell.focus(), Focus::Session);

        asks(&mut shell);
        let events = press(&mut shell, "enter");
        assert_eq!(events.last(), Some(&TabsEvent::EndAsked(named("a"))));
        assert_eq!(tabs(&shell), "[the b]");
    }
}

#[test]
fn the_rest_of_what_i_type_is_no_answer_to_the_question_however_long_it_is() {
    let mut shell = with(&["a"]);
    press(&mut shell, "t");
    press(&mut shell, "cmd-w");
    closes(&mut shell, "a", EndsWithIt::AProgram);
    let after = |ms| now() + chrono::TimeDelta::milliseconds(ms);
    for at in [200, 450, 700, 1300, 1900] {
        assert!(shell.keys_rest(after(at)), "the key at {at} ms is typed on");
    }
    assert!(!shell.keys_rest(after(3000)), "this one is the answer");
}

#[derive(Debug, Clone, Copy)]
enum GoesOn {
    TypedIn(TypedIn),
    WentToAnother,
    StartedAnother,
}

impl GoesOn {
    fn in_the(self, shell: &mut Shell) {
        match self {
            Self::TypedIn(typed_in) => {
                shell.handle(ShellInput::Typed(typed_in), now());
            }
            Self::WentToAnother => {
                let b = TabCommand::GoTo(Tab::Session(SessionId::from("b")));
                run(shell, ShellCommand::Tabs(b));
            }
            Self::StartedAnother => {
                ask_for_a_shell(shell);
            }
        }
    }
}

#[test]
fn a_tab_stays_when_i_typed_or_went_to_another_one_since_i_closed_it() {
    let goes_on = [
        GoesOn::TypedIn(TypedIn::TheSession),
        GoesOn::TypedIn(TypedIn::AField),
        GoesOn::WentToAnother,
        GoesOn::StartedAnother,
    ];
    for ends in [
        EndsWithIt::Nothing,
        EndsWithIt::AProgram,
        EndsWithIt::NotKnown,
    ] {
        for what in goes_on {
            let mut shell = with(&["a", "b"]);
            press(&mut shell, "t");
            press(&mut shell, "cmd-w");
            what.in_the(&mut shell);
            let front = tabs(&shell);
            assert_eq!(closes(&mut shell, "a", ends), [], "{what:?}");
            assert_eq!(shell.session_menu(), None, "{what:?}");
            assert_eq!(tabs(&shell), front, "{what:?}");

            let a = TabCommand::Close(Tab::Session(SessionId::from("a")));
            let again = run(&mut shell, ShellCommand::Tabs(a));
            assert_eq!(again, [TabsEvent::CloseAsked(named("a"))], "{what:?}");
        }
    }
}

#[test]
fn an_answer_from_before_i_typed_says_nothing_of_a_tab_that_i_close_again() {
    let mut shell = with(&["a", "b"]);
    press(&mut shell, "t");
    press(&mut shell, "cmd-w");
    shell.handle(ShellInput::Typed(TypedIn::TheSession), now());
    assert_eq!(
        press(&mut shell, "cmd-w"),
        [],
        "the first one is not answered"
    );
    assert_eq!(closes(&mut shell, "a", EndsWithIt::Nothing), []);
    assert_eq!(tabs(&shell), "[the a] the b");
}

#[test]
fn an_answer_that_took_long_may_be_old_so_it_asks_first() {
    let holds_for = chrono::TimeDelta::seconds(3);
    let config = ShellConfig {
        nothing_runs_holds_for: holds_for,
    };
    let answered_after = |took| {
        let mut shell = Shell::with_config(config);
        open(&mut shell, workspace(&["a", "b"]));
        press(&mut shell, "t");
        press(&mut shell, "cmd-w");
        closes_at(&mut shell, "a", EndsWithIt::Nothing, now() + took);
        shell
    };
    assert_eq!(tabs(&answered_after(holds_for)), "[the b]");
    let late = answered_after(holds_for + chrono::TimeDelta::milliseconds(1));
    assert!(late.session_menu().is_some_and(|it| it.asks.is_some()));
    assert_eq!(tabs(&late), "[the a] the b");
}

#[test]
fn a_session_that_komrade_did_not_start_is_never_ended_with_its_tab() {
    let not_ours = |id: &&str| SessionName {
        started_by: StartedBy::NotKnown,
        ..named(id)
    };
    let mut shell = Shell::new();
    let sessions = ["a", "b"].iter().map(not_ours).collect();
    open(
        &mut shell,
        OpenWorkspace {
            sessions,
            ..workspace(&[])
        },
    );
    press(&mut shell, "t");
    let events = press(&mut shell, "cmd-w");
    assert!(matches!(
        events[..],
        [TabsEvent::SessionLeft(_), TabsEvent::InSight { .. }]
    ));
    assert_eq!(tabs(&shell), "[the b]");
    assert_eq!(closes(&mut shell, "a", EndsWithIt::Nothing), []);

    let goes = TabCommand::GoTo(Tab::Session(SessionId::from("a")));
    run(&mut shell, ShellCommand::Tabs(goes));
    assert_eq!(tabs(&shell), "the b [the a]");
    let at = MenuAt::Button;
    let session = SessionId::from("a");
    run(&mut shell, ShellCommand::OpenSessionMenu { session, at });
    assert!(menu(&shell).contains(&"Close the tab".to_owned()));
}

#[test]
fn a_tab_stays_when_i_went_to_another_workspace_and_no_question_comes_over_the_palette() {
    let elsewhere = |shell: &mut Shell| {
        let another = OpenWorkspace {
            row: RowId::new("two"),
            ..workspace(&["c"])
        };
        let a = (SessionId::from("a"), RowId::new("one"));
        let c = (SessionId::from("c"), RowId::new("two"));
        let sessions_at = [a, c].into();
        let open = Some(another);
        shell.handle(ShellInput::Opened { open, sessions_at }, now());
    };
    let closed = || {
        let mut shell = with(&["a"]);
        press(&mut shell, "t");
        press(&mut shell, "cmd-w");
        shell
    };
    let mut shell = closed();
    elsewhere(&mut shell);
    let (front, focus) = (tabs(&shell), shell.focus());
    assert_eq!(closes(&mut shell, "a", EndsWithIt::AProgram), []);
    assert_eq!(shell.session_menu(), None);

    let mut shell = closed();
    elsewhere(&mut shell);
    assert_eq!(closes(&mut shell, "a", EndsWithIt::Nothing), []);
    assert_eq!((tabs(&shell), shell.focus()), (front, focus));

    let mut shell = closed();
    press(&mut shell, "cmd-k");
    assert_eq!(closes(&mut shell, "a", EndsWithIt::AProgram), []);
    assert_eq!(shell.session_menu(), None, "I am in the palette");
}

#[test]
fn a_session_that_i_end_leaves_at_once_and_comes_back_to_its_place_when_it_does_not_end() {
    let mut shell = with(&["a", "b"]);
    press(&mut shell, "t");
    let events = end(&mut shell);
    assert_eq!(
        events[0],
        TabsEvent::SessionLeft(SessionId::from("a")),
        "its terminal is let go of"
    );
    assert_eq!(events.last(), Some(&TabsEvent::EndAsked(named("a"))));
    assert_eq!(tabs(&shell), "[the b]");
    assert_eq!(shell.focus(), Focus::Session, "the next tab has the keys");
    assert_eq!(shell.new_tab_offers()[0].title, "Claude");

    // The workspace has it until the daemon says otherwise.
    open(&mut shell, workspace(&["a", "b"]));
    assert_eq!(tabs(&shell), "[the b]");

    let answer = not_done("no server");
    let session = named("a");
    shell.handle(ShellInput::EndAnswered { session, answer }, now());
    assert_eq!(tabs(&shell), "the a [the b]");
    assert_eq!(shell.focus(), Focus::Session);
    let toast = &shell.toasts()[0].toast;
    assert_eq!(toast.title, "the a did not end");
    assert_eq!(toast.reason, "no server");
}

#[test]
fn an_end_without_an_answer_is_said_to_be_unknown_unless_the_session_is_gone() {
    let answered = |shell: &mut Shell| {
        let (session, answer) = (named("a"), not_known());
        shell.handle(ShellInput::EndAnswered { session, answer }, now());
    };
    let mut shell = with(&["a", "b"]);
    end(&mut shell);
    answered(&mut shell);
    let toast = &shell.toasts()[0].toast;
    assert_eq!(toast.title, "It is not known whether the a ended");
    assert_eq!(tabs(&shell), "the a [the b]");

    let mut shell = with(&["a", "b"]);
    end(&mut shell);
    open(&mut shell, workspace(&["b"]));
    answered(&mut shell);
    assert!(shell.toasts().is_empty(), "it did end");
    assert_eq!(tabs(&shell), "[the b]");
}

#[test]
fn the_menu_of_a_session_that_just_left_does_not_open_for_the_one_in_front() {
    let mut shell = with(&["a", "b"]);
    let front = tabs(&shell);
    for at in [MenuAt::Button, MenuAt::Pointer { x: 400, y: 20 }] {
        let session = SessionId::from("gone");
        run(&mut shell, ShellCommand::OpenSessionMenu { session, at });
        assert_eq!(shell.session_menu(), None);
        assert_eq!(tabs(&shell), front);
    }
}

#[test]
fn ending_the_last_one_puts_the_keys_in_the_list() {
    let mut shell = with(&["a"]);
    press(&mut shell, "t");
    end(&mut shell);
    assert_eq!(tabs(&shell), "");
    assert_eq!(shell.focus(), Focus::Commands);
    assert!(shell.tabs().without_a_tab.is_empty());
    let to_it = run(&mut shell, ShellCommand::Tabs(TabCommand::GoToSession));
    assert_eq!(to_it, [], "there is none to go to");
}

#[test]
fn the_menu_closes_when_its_session_leaves_and_a_press_on_a_line_that_is_gone_does_nothing() {
    let mut shell = with(&["a", "b"]);
    press(&mut shell, "t");
    run(&mut shell, ShellCommand::AskToEnd);
    let gone = MenuCommand::ChooseLine(MenuLine::CloseTheTab);
    assert_eq!(run(&mut shell, ShellCommand::Menu(gone)), []);
    assert!(shell.session_menu().is_some());

    open(&mut shell, workspace(&["b"]));
    assert_eq!(shell.session_menu(), None);
    assert_eq!(shell.focus(), Focus::Commands);

    run(
        &mut shell,
        ShellCommand::Tabs(TabCommand::GoTo(Tab::Changes)),
    );
    run(&mut shell, ShellCommand::AskToEnd);
    assert_eq!(shell.session_menu(), None, "no session is in front");
}

#[test]
fn what_my_terminal_shows_is_told_for_a_moment_and_what_it_does_not_is_a_toast() {
    let mut shell = with(&["a"]);
    run(
        &mut shell,
        ShellCommand::OpenSessionMenu {
            session: SessionId::from("a"),
            at: MenuAt::Button,
        },
    );
    assert_eq!(
        press(&mut shell, "enter"),
        [TabsEvent::TerminalAsked(named("a"))]
    );
    let answered = |answer| ShellInput::TerminalAnswered {
        session: named("a"),
        answer,
    };
    shell.handle(answered(Ok(())), now());
    assert_eq!(shell.told(now()), Some("Opened the a in your terminal"));
    let over = now() + TOLD_FOR;
    assert_eq!(shell.wakes_at(), Some(over));
    shell.handle(ShellInput::TimePassed, over);
    assert_eq!((shell.told(over), shell.wakes_at()), (None, None));

    shell.handle(answered(not_done("tmux is not installed")), now());
    let toast = &shell.toasts()[0].toast;
    assert_eq!(toast.title, "the a did not open in your terminal");
}

#[test]
fn a_file_is_looked_for_from_anywhere_in_a_workspace_and_its_key_closes_that_again() {
    let page = |shell: &Shell| match shell.over() {
        Over::Palette(palette) => Some(palette.page().clone()),
        _ => None,
    };
    let mut shell = with(&["a"]);
    for (key, focus) in [("cmd-l", Focus::Commands), ("t", Focus::Session)] {
        press(&mut shell, key);
        assert_eq!(shell.focus(), focus);
        press(&mut shell, "cmd-p");
        assert_eq!(page(&shell), Some(Page::FILES));
        press(&mut shell, "cmd-p");
        assert_eq!((page(&shell), shell.focus()), (None, focus));
    }
    for first in [Page::EVERYTHING, Page::NEW_TAB, Page::DISPLAY_OPTIONS] {
        run(&mut shell, ShellCommand::Open(first));
        press(&mut shell, "cmd-p");
        assert_eq!(page(&shell), Some(Page::FILES));
        press(&mut shell, "cmd-p");
    }

    let place = ShellCommand::Show(Screen::Questions);
    shell.handle(ShellInput::Command(place), now());
    assert_eq!(shell.command_for("cmd-p"), None, "a place covers the tabs");
    let mut shell = Shell::new();
    press(&mut shell, "cmd-p");
    assert_eq!(page(&shell), None, "nothing is open");
}

#[test]
fn a_search_that_finds_no_file_leaves_the_palette_open_until_what_it_searches_is_gone() {
    let mut shell = with(&["a"]);
    press(&mut shell, "cmd-p");
    let shown = shell.palette_over::<String>(Vec::new());
    assert_eq!(shown.expect("it is open").lines, []);

    let open = None;
    let sessions_at = BTreeMap::new();
    shell.handle(ShellInput::Opened { open, sessions_at }, now());
    assert_eq!(shell.palette_over::<String>(Vec::new()), None);
    assert_eq!(shell.over(), &Over::Nothing);
}
