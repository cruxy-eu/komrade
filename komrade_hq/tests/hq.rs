//! The app as one state: what one feature says reaches the others, as the window drives it.

use komrade_hq::hq::{Command, Effect, Event, Hq, Input, Routed, fixtures, route};
use komrade_hq_change::{ChangeCommand, ChangeEvent, ChangeInput, ChangeView, Subject};
use komrade_hq_inbox::{InboxCommand, InboxEvent, SelectedRow};
use komrade_hq_shell::{
    Connection, FilePath, Focus, PullRequestRef, Refusal, RowId, ShellInput, Timestamp,
};

fn morning() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn noon() -> Timestamp {
    "2026-01-01T12:00:00Z".parse().unwrap()
}

/// A window over the fixtures: their inbox, and what its pull requests change.
fn over_the_fixtures() -> Hq {
    let mut hq = Hq::new();
    hq.handle(Input::Review(fixtures::snapshot()), morning());
    for (row, files) in fixtures::files() {
        hq.handle(Input::Files { row, files }, morning());
    }
    hq
}

fn in_the_inbox(hq: &mut Hq, command: InboxCommand) {
    let effects = hq.handle(Input::Command(Command::Inbox(command)), morning());
    assert_eq!(
        effects,
        [],
        "a command of the inbox asks nothing of the tasks"
    );
}

fn in_the_change(hq: &mut Hq, command: ChangeCommand) {
    let effects = hq.handle(Input::Command(Command::Change(command)), morning());
    assert_eq!(
        effects,
        [],
        "a command of the change asks nothing of the tasks"
    );
}

/// The path of the file I am at.
fn at(hq: &Hq) -> String {
    match hq.view().change {
        ChangeView::Files(files) => {
            let diff = files.diff.as_ref().expect("a file I am at");
            diff.path.to_string()
        }
        other => panic!("the files of the selected row, and not {other:?}"),
    }
}

fn caps(hq: &Hq) -> Vec<&'static str> {
    let hints = hq.view().hints;
    hints
        .iter()
        .flat_map(|hint| hint.keys.iter().copied())
        .collect()
}

/// A row of a worktree of `acme/widgets`.
fn login() -> RowId {
    RowId::new("worktree:/work/acme/widgets/login")
}

/// The pull request on the branch of that row.
fn its_pull_request() -> PullRequestRef {
    PullRequestRef {
        repository: "example.com/acme/widgets".parse().unwrap(),
        number: 12,
    }
}

#[test]
fn the_selection_of_the_inbox_is_the_row_that_the_change_shows() {
    let selected = |pull_request| {
        Event::Inbox(InboxEvent::Selected(Some(SelectedRow {
            row: login(),
            pull_request,
        })))
    };
    let show = |subject| vec![Routed::Change(ChangeInput::Show(subject))];

    assert_eq!(
        route(selected(Some(its_pull_request()))),
        show(Subject::PullRequest {
            row: login(),
            pull_request: its_pull_request(),
        })
    );
    assert_eq!(route(selected(None)), show(Subject::Row { row: login() }));
    assert_eq!(
        route(Event::Inbox(InboxEvent::Selected(None))),
        show(Subject::Nothing)
    );
}

#[test]
fn the_search_field_of_the_inbox_takes_the_keys_and_gives_them_back() {
    assert_eq!(
        route(Event::Inbox(InboxEvent::SearchEntered)),
        [Routed::Shell(ShellInput::Focused(Focus::Text))]
    );
    assert_eq!(
        route(Event::Inbox(InboxEvent::SearchLeft)),
        [Routed::Shell(ShellInput::Focused(Focus::Commands))]
    );
}

#[test]
fn a_file_that_i_come_to_concerns_nobody_yet() {
    let opened = ChangeEvent::FileOpened {
        row: login(),
        path: FilePath::new("src/login.rs"),
    };

    assert_eq!(route(Event::Change(opened)), []);
}

#[test]
fn a_window_that_opens_follows_review_and_refreshes_when_it_comes_to_the_front_while_live() {
    let mut hq = Hq::new();

    assert_eq!(hq.handle(Input::WindowOpened, morning()), [Effect::Follow]);
    assert_eq!(hq.handle(Input::WindowActivated, morning()), []);
    assert_eq!(hq.view().connection, Connection::Connecting);
    assert_eq!(hq.view().as_of, None);

    hq.handle(Input::Review(fixtures::snapshot()), morning());
    assert_eq!(hq.view().connection, Connection::Live);
    assert_eq!(hq.handle(Input::WindowActivated, noon()), [Effect::Refresh]);
}

#[test]
fn a_stream_that_does_not_open_says_why_and_keeps_what_the_window_held() {
    let mut hq = over_the_fixtures();
    let rows = hq.view().inbox.all;

    assert_eq!(hq.handle(Input::StreamEnded, noon()), [Effect::Follow]);
    assert_eq!(hq.view().connection, Connection::Connecting);

    let refused = hq.handle(Input::StreamRefused(Refusal::Unreachable), noon());
    assert_eq!(refused, [], "the tasks try again by themselves");
    let view = hq.view();
    assert_eq!(view.connection, Connection::NoDaemon);
    assert_eq!(view.inbox.all, rows);
    assert_eq!(
        view.as_of,
        Some(morning()),
        "it is as old as the last message"
    );
}

#[test]
fn every_pull_request_of_the_fixtures_has_files_that_read_and_no_other_row_has() {
    let mut hq = over_the_fixtures();

    let rows: Vec<(RowId, bool)> = hq
        .view()
        .inbox
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| (row.id.clone(), row.number.is_some()))
        .collect();
    for (row, has_pull_request) in &rows {
        in_the_inbox(&mut hq, InboxCommand::SelectRow { row: row.clone() });
        match (hq.view().change, has_pull_request) {
            (ChangeView::Files(files), true) => assert!(files.count > 0, "`{row}` changes a file"),
            (ChangeView::NoPullRequest, false) => {}
            (change, _) => panic!("`{row}` shows {change:?}"),
        }
    }
    let with_pull_request = rows.iter().filter(|(_, has)| *has).count();
    assert_eq!(fixtures::files().len(), with_pull_request);
}

#[test]
fn another_row_opens_on_its_own_first_file_and_so_does_the_first_one_again() {
    let mut hq = over_the_fixtures();
    in_the_inbox(&mut hq, InboxCommand::NextRow);
    let first_file = at(&hq);
    in_the_change(&mut hq, ChangeCommand::NextFile);
    assert_ne!(at(&hq), first_file);

    in_the_inbox(&mut hq, InboxCommand::NextRow);
    in_the_inbox(&mut hq, InboxCommand::PreviousRow);

    assert_eq!(at(&hq), first_file);
}

#[test]
fn a_key_runs_the_command_of_the_feature_that_binds_it_and_is_text_in_the_search_field() {
    let mut hq = over_the_fixtures();
    assert_eq!(hq.focus(), Focus::Commands);
    assert_eq!(
        hq.command_for("j"),
        Some(Command::Inbox(InboxCommand::NextRow))
    );
    assert_eq!(
        hq.command_for("n"),
        Some(Command::Change(ChangeCommand::NextFile))
    );
    assert_eq!(
        hq.command_for("x"),
        Some(Command::Change(ChangeCommand::ToggleFold))
    );

    in_the_inbox(&mut hq, InboxCommand::OpenSearch);
    assert_eq!(hq.focus(), Focus::Text);
    assert_eq!(hq.command_for("j"), None);
    assert_eq!(hq.command_for("n"), None);
    assert_eq!(hq.command_for("x"), None);
    assert_eq!(
        hq.command_for("enter"),
        Some(Command::Inbox(InboxCommand::KeepSearch))
    );

    in_the_inbox(&mut hq, InboxCommand::CloseSearch);
    assert_eq!(hq.focus(), Focus::Commands);
}

#[test]
fn no_key_is_bound_by_two_features_where_the_keys_are() {
    for of_the_inbox in &komrade_hq_inbox::KEYMAP {
        for of_the_change in &komrade_hq_change::KEYMAP {
            assert!(
                (of_the_inbox.key, of_the_inbox.focus) != (of_the_change.key, of_the_change.focus),
                "`{}` is bound twice",
                of_the_inbox.key
            );
        }
    }
}

#[test]
fn the_hints_name_the_keys_that_move_before_the_keys_that_act() {
    let mut hq = over_the_fixtures();
    assert_eq!(
        caps(&hq),
        ["J", "K", "/"],
        "the first row has no pull request"
    );

    in_the_inbox(&mut hq, InboxCommand::NextRow);
    assert_eq!(caps(&hq), ["J", "K", "N", "P", "/", "X"]);

    in_the_inbox(&mut hq, InboxCommand::OpenSearch);
    assert_eq!(caps(&hq), ["↵", "esc"]);

    in_the_inbox(
        &mut hq,
        InboxCommand::Search {
            query: "operations".to_owned(),
        },
    );
    in_the_inbox(&mut hq, InboxCommand::KeepSearch);
    assert_eq!(caps(&hq), ["J", "K", "N", "P", "/", "esc", "X"]);
}
