//! Starting a shell, the menu of a session, and ending one, with where the front and the keys go.

use std::collections::BTreeMap;

use komrade_hq_shell::{
    Focus, MenuAt, MenuCommand, MenuLine, OpenWorkspace, Over, Page, RowId, SessionName, Shell,
    ShellCommand, ShellEffect, ShellInput, ShellStart, TOLD_FOR, Tab, TabCommand, TabsEvent,
    Timestamp, WorkspaceKind,
};
use komrade_kernel::SessionId;

fn now() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn named(id: &str) -> SessionName {
    SessionName {
        id: SessionId::from(id),
        name: format!("the {id}"),
    }
}

fn workspace(sessions: &[&str]) -> OpenWorkspace {
    OpenWorkspace {
        row: RowId::new("one"),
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
    let tabs = shell.tabs().tabs;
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
fn ask_for_a_shell(shell: &mut Shell) -> ShellStart {
    let events = run(shell, ShellCommand::Tabs(TabCommand::StartShell));
    match events.as_slice() {
        [TabsEvent::ShellAsked(start)] => start.clone(),
        other => panic!("a shell is asked for, and nothing else: {other:?}"),
    }
}

fn started(shell: &mut Shell, start: ShellStart, session: &str) {
    let answer = Ok(SessionId::from(session));
    shell.handle(ShellInput::ShellAnswered { start, answer }, now());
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
    assert_eq!(tabs(&shell), "the a [the b] the c", "it may be another's");
    started(&mut shell, start, "c");
    assert_eq!(tabs(&shell), "the a the b [the c]");
}

#[test]
fn a_shell_stays_behind_once_i_went_elsewhere() {
    let elsewhere = [
        ShellInput::WentToTheList,
        ShellInput::Focused(Focus::Text),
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

    // Of two that I ask for, the last one comes to the front.
    let mut shell = with(&["a"]);
    let first = ask_for_a_shell(&mut shell);
    let second = ask_for_a_shell(&mut shell);
    started(&mut shell, second, "c");
    started(&mut shell, first, "b");
    open(&mut shell, workspace(&["a", "b", "c"]));
    assert_eq!(tabs(&shell), "the a the b [the c]");
}

#[test]
fn a_shell_that_does_not_start_is_said_and_a_pull_request_alone_starts_none() {
    let mut shell = with(&[]);
    let start = ask_for_a_shell(&mut shell);
    let answer = Err("the directory is gone".to_owned());
    shell.handle(ShellInput::ShellAnswered { start, answer }, now());
    let toast = &shell.toasts()[0].toast;
    assert_eq!(toast.title, "A shell did not start in one");
    assert_eq!(toast.reason, "the directory is gone");

    let alone = OpenWorkspace {
        kind: WorkspaceKind::PullRequestAlone,
        ..workspace(&[])
    };
    open(&mut shell, alone);
    let start = ShellCommand::Tabs(TabCommand::StartShell);
    assert_eq!(run(&mut shell, start), []);
    assert!(shell.new_tab_offers().is_empty());
}

#[test]
fn the_plus_offers_the_sessions_without_a_tab_a_shell_and_changes() {
    let mut shell = with(&["a", "b"]);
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
        ["> Open in my terminal", "Close the tab", "End the session…"]
    );

    press(&mut shell, "up");
    assert_eq!(press(&mut shell, "enter"), [], "it only asks");
    let view = shell.session_menu().unwrap();
    assert_eq!(
        view.asks.as_deref(),
        Some("End the b? What runs in it stops.")
    );
    assert_eq!(view.opened, at);
    assert_eq!(menu(&shell), ["> Keep it running", "End the b"]);
    press(&mut shell, "enter");
    assert_eq!(shell.session_menu(), None);
    assert_eq!(tabs(&shell), "the a [the b]");
    assert_eq!(shell.focus(), Focus::Session);
}

/// Ends the session in front, by its question.
fn end(shell: &mut Shell) -> Vec<TabsEvent> {
    run(shell, ShellCommand::AskToEnd);
    press(shell, "down");
    press(shell, "enter")
}

#[test]
fn a_session_that_i_end_leaves_at_once_and_comes_back_behind_when_it_does_not_end() {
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
    assert_eq!(shell.new_tab_offers()[0].title, "Plain shell");

    // The workspace has it until the daemon says otherwise.
    open(&mut shell, workspace(&["a", "b"]));
    assert_eq!(tabs(&shell), "[the b]");

    let answer = Err("no server".to_owned());
    let session = named("a");
    shell.handle(ShellInput::EndAnswered { session, answer }, now());
    assert_eq!(tabs(&shell), "[the b] the a");
    assert_eq!(shell.focus(), Focus::Session);
    let toast = &shell.toasts()[0].toast;
    assert_eq!(toast.title, "the a did not end");
    assert_eq!(toast.reason, "no server");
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

    shell.handle(answered(Err("tmux is not installed".to_owned())), now());
    let toast = &shell.toasts()[0].toast;
    assert_eq!(toast.title, "the a did not open in your terminal");
}
