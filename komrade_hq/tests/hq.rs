//! The app as one state: what one feature says reaches the others, as the window drives it.

use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_hq::hq::{Command, Effect, Event, Hq, Input, Routed, fixtures, route};
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeOptions, ChangeView, DiffScope, FileTree,
    Subject, TreeRow,
};
use komrade_hq_inbox::{DisplayOptions, InboxCommand, InboxEvent, SelectedRow};
use komrade_hq_shell::{
    ChangeRef, Connection, FilePath, Focus, Refreshing, Refusal, RowId, SelectedBy, ShellCommand,
    ShellInput, Timestamp, ToastCommand, UnreadCounts,
};

fn morning() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn noon() -> Timestamp {
    "2026-01-01T12:00:00Z".parse().unwrap()
}

/// A window over the fixtures: their inbox, and what the changes of its rows hold.
fn over_the_fixtures() -> Hq {
    let mut hq = Hq::new();
    hq.handle(Input::Review(fixtures::snapshot()), morning());
    for said in fixtures::changes() {
        hq.handle(said, morning());
    }
    hq
}

/// Runs a command of the inbox, and returns the change that the tasks were told to look at, when they were told.
fn in_the_inbox(hq: &mut Hq, command: InboxCommand) -> Option<Option<ChangeRef>> {
    let effects = hq.handle(Input::Command(Command::Inbox(command)), morning());
    let mut looked = None;
    for effect in effects {
        match effect {
            Effect::LookAt { change, .. } => looked = Some(change),
            other => panic!("a command of the inbox asks the tasks to look, and not {other:?}"),
        }
    }
    looked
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
            let diff = files.code.file().expect("a file I am at");
            diff.head.path.to_string()
        }
        other => panic!("the files of the selected row, and not {other:?}"),
    }
}

/// The path of the last file of the selected row.
fn last_file(hq: &Hq) -> FilePath {
    let ChangeView::Files(files) = hq.view().change else {
        panic!("the files of the selected row");
    };
    let mut rows = files.tree.rows.iter().rev();
    let last = rows.find_map(|row| match row {
        TreeRow::File(file) => Some(file.path.clone()),
        TreeRow::Folder(_) => None,
    });
    last.expect("the change has a file")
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

/// The change that the branch of that row names.
fn its_change() -> ChangeRef {
    ChangeRef {
        repository: "example.com/acme/widgets".parse().unwrap(),
        branch: "feature/login".to_owned(),
    }
}

#[test]
fn the_selection_of_the_inbox_is_the_row_that_the_change_shows_and_the_change_that_the_window_looks_at()
 {
    let selected = |change| {
        Event::Inbox(InboxEvent::Selected(Some(SelectedRow {
            row: login(),
            change,
            by: SelectedBy::Me,
        })))
    };
    let shown = |subject, by, looked| {
        vec![
            Routed::Change(ChangeInput::Show { subject, by }),
            Routed::Shell(ShellInput::Looked(looked)),
        ]
    };

    assert_eq!(
        route(selected(Some(its_change()))),
        shown(
            Subject::Change {
                row: login(),
                change: its_change(),
            },
            SelectedBy::Me,
            Some(its_change())
        )
    );
    assert_eq!(
        route(selected(None)),
        shown(Subject::Row { row: login() }, SelectedBy::Me, None)
    );
    assert_eq!(
        route(Event::Inbox(InboxEvent::Selected(None))),
        shown(Subject::Nothing, SelectedBy::Itself, None)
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
    assert_eq!(
        route(Event::Inbox(InboxEvent::MenuEntered)),
        [Routed::Shell(ShellInput::Focused(Focus::Menu))]
    );
    assert_eq!(
        route(Event::Inbox(InboxEvent::MenuLeft)),
        [Routed::Shell(ShellInput::MenuLeft)]
    );
}

#[test]
fn sources_that_say_how_current_they_are_answer_the_refresh_of_the_shell() {
    assert_eq!(
        route(Event::Inbox(InboxEvent::SourcesChanged)),
        [Routed::Shell(ShellInput::SourcesChanged)]
    );
}

#[test]
fn command_r_and_the_button_refresh_review_and_wait_for_its_sources() {
    let mut hq = Hq::new();
    hq.handle(Input::Review(fixtures::snapshot()), morning());

    let command = hq.command_for("cmd-r").expect("⌘R runs a command");
    assert_eq!(command, Command::Shell(ShellCommand::Refresh));
    assert_eq!(hq.command_for("r"), None, "R alone is the seen mark");
    assert!(hq.view().hints.iter().any(|hint| hint.keys == ["⌘R"]));

    // The button runs the same command as the key.
    assert_eq!(
        hq.handle(Input::Command(command), noon()),
        [Effect::Refresh]
    );
    assert_eq!(hq.refreshing(noon()), Refreshing::Asking);

    let StreamMessage::Snapshot(mut answered) = fixtures::snapshot() else {
        panic!("the fixtures start with a snapshot");
    };
    for source in &mut answered.state.sources {
        source.status = komrade_review_client::SourceStatus::Current { at: noon() };
    }
    hq.handle(Input::Review(StreamMessage::Resync(answered)), noon());
    assert_eq!(hq.refreshing(noon()), Refreshing::Idle);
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
fn what_i_copy_of_the_code_goes_to_the_clipboard() {
    let copied = ChangeEvent::Copied {
        text: "let name = \"world\";".to_owned(),
    };

    assert_eq!(
        route(Event::Change(copied)),
        [Routed::Task(Effect::Copy {
            text: "let name = \"world\";".to_owned()
        })]
    );
}

#[test]
fn command_c_copies_and_command_a_selects_all_while_the_keys_are_at_the_window() {
    let hq = over_the_fixtures();

    assert_eq!(
        hq.command_for("cmd-c"),
        Some(Command::Change(ChangeCommand::Copy))
    );
    assert_eq!(
        hq.command_for("cmd-a"),
        Some(Command::Change(ChangeCommand::SelectAll))
    );
}

#[test]
fn command_1_hides_and_shows_the_file_tree_and_option_f_does_nothing() {
    let hq = over_the_fixtures();

    assert_eq!(
        hq.command_for("cmd-1"),
        Some(Command::Change(ChangeCommand::ToggleFileTree))
    );
    assert_eq!(hq.command_for("alt-f"), None);
}

#[test]
fn a_window_that_opens_follows_review_and_the_sessions_and_refreshes_when_it_comes_to_the_front_while_live()
 {
    let mut hq = Hq::new();

    assert_eq!(
        hq.handle(Input::WindowOpened, morning()),
        [
            Effect::Follow {
                unread: UnreadCounts::Pushed
            },
            Effect::FollowSessions,
        ]
    );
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

    assert_eq!(
        hq.handle(Input::StreamEnded, noon()),
        [Effect::Follow {
            unread: UnreadCounts::Pushed
        }]
    );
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
        .flat_map(|group| group.tiles())
        .flat_map(|tile| match tile.lines.as_slice() {
            [] => vec![(tile.id.clone(), false)],
            lines => lines
                .iter()
                .map(|line| (line.id.clone(), line.number.is_some()))
                .collect(),
        })
        .collect();
    for (row, has_pull_request) in &rows {
        in_the_inbox(&mut hq, InboxCommand::SelectRow { row: row.clone() });
        match (hq.view().change, has_pull_request) {
            (ChangeView::Files(files), true) => assert!(files.count > 0, "`{row}` changes a file"),
            (ChangeView::NoPullRequest | ChangeView::NoBranch, false) => {}
            (change, _) => panic!("`{row}` shows {change:?}"),
        }
    }
    assert!(rows.iter().any(|(_, has_pull_request)| !has_pull_request));
}

#[test]
fn the_tasks_look_at_the_change_of_the_selected_row_and_at_none_when_no_row_is_selected() {
    let mut hq = Hq::new();
    let changes = komrade_hq_inbox::fixtures::changes();
    let named = |branch: &str| {
        changes
            .iter()
            .find(|named| named.change.branch == branch)
            .expect("a row of the fixtures names the branch")
    };
    let (first, second) = (named("feature/api/operations"), named("main"));

    // The first row of the inbox, the item that changed last, is selected as soon as there is one.
    let arrived = hq.handle(Input::Review(fixtures::snapshot()), morning());
    assert_eq!(
        arrived,
        [Effect::LookAt {
            change: Some(first.change.clone()),
            unread: UnreadCounts::Pushed,
        }]
    );
    assert_eq!(hq.view().change, &ChangeView::Waiting);
    assert_eq!(hq.view().change_connection, Connection::Connecting);

    let select =
        |hq: &mut Hq, row: &RowId| in_the_inbox(hq, InboxCommand::SelectRow { row: row.clone() });
    assert_eq!(
        select(&mut hq, &first.row),
        None,
        "the same row is the same look"
    );
    assert_eq!(
        select(&mut hq, &second.row),
        Some(Some(second.change.clone()))
    );

    // An inbox with no row has no selection, and the window looks at no change.
    let empty = StreamMessage::Resync(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(2),
        state: komrade_review_client::Inbox::default(),
    });
    assert_eq!(
        hq.handle(Input::Review(empty), noon()),
        [Effect::LookAt {
            change: None,
            unread: UnreadCounts::Pushed,
        }]
    );
    assert_eq!(hq.view().change, &ChangeView::NoSelection);
}

#[test]
fn what_the_stream_of_the_looked_at_change_brings_is_shown_and_says_how_that_stream_stands() {
    let mut hq = Hq::new();
    hq.handle(Input::Review(fixtures::snapshot()), morning());
    let said = komrade_hq_change::fixtures::changes().remove(0);
    let row = komrade_hq_inbox::fixtures::changes()
        .into_iter()
        .find(|named| named.change == said.change)
        .expect("a row of the fixtures names the change")
        .row;
    in_the_inbox(&mut hq, InboxCommand::SelectRow { row });
    let change = said.change.clone();

    // A change that the window looked at before says nothing of the stream that it follows now.
    let other = komrade_hq_change::fixtures::changes().remove(1);
    hq.handle(
        Input::Change {
            change: other.change,
            message: Box::new(other.message),
        },
        morning(),
    );
    assert_eq!(hq.view().change_connection, Connection::Connecting);

    let content = Input::Change {
        change: change.clone(),
        message: Box::new(said.message),
    };
    assert_eq!(hq.handle(content, noon()), []);
    let view = hq.view();
    assert_eq!(view.change_connection, Connection::Live);
    assert!(matches!(view.change, ChangeView::Files(_)));

    // A stream that ends by itself is opened again, and one of a change that review does not know is not.
    let ended = Input::ChangeEnded {
        change: change.clone(),
    };
    assert_eq!(
        hq.handle(ended, noon()),
        [Effect::LookAt {
            change: Some(change.clone()),
            unread: UnreadCounts::Pushed,
        }]
    );
    assert_eq!(hq.view().change_connection, Connection::Connecting);
    let not_known = Input::ChangeRefused {
        change,
        refusal: Refusal::NotKnown,
    };
    assert_eq!(hq.handle(not_known, noon()), []);
    assert_eq!(hq.view().change_connection, Connection::NotKnown);
}

#[test]
fn another_row_opens_on_its_own_first_file_and_so_does_the_first_one_again() {
    let mut hq = over_the_fixtures();
    in_the_inbox(&mut hq, InboxCommand::NextRow);
    let first_file = at(&hq);
    let path = last_file(&hq);
    in_the_change(&mut hq, ChangeCommand::SelectFile { path });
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
fn the_sessions_say_what_each_session_of_the_list_is_and_their_stream_is_followed_again() {
    let mut hq = over_the_fixtures();
    let said = Input::Sessions(fixtures::sessions_at(morning()));

    assert_eq!(hq.handle(said, morning()), []);

    let tiles = hq.view().inbox.groups.iter().flat_map(|it| it.tiles());
    let sessions: Vec<_> = tiles.flat_map(|tile| &tile.sessions).collect();
    assert!(!sessions.is_empty());
    for session in sessions {
        assert!(session.terminal.is_some(), "`{}` is known", session.name);
    }
    let refused = Input::SessionsRefused(Refusal::NotServed);
    assert_eq!(hq.handle(refused, noon()), []);
    assert_eq!(
        hq.view().connection,
        Connection::Live,
        "review is as it was"
    );
    assert_eq!(
        hq.handle(Input::SessionsEnded, noon()),
        [Effect::FollowSessions]
    );
    let view = hq.view();
    assert_eq!(view.sessions_connection, Connection::Connecting);
    assert_eq!(view.sessions_as_of, Some(morning()));
    let mut tiles = view.inbox.groups.iter().flat_map(|it| it.tiles());
    assert!(
        tiles.all(|tile| tile.sessions.is_empty()),
        "nobody says how they stand"
    );
}

#[test]
fn choosing_the_session_of_a_row_asks_the_tasks_to_open_it() {
    let session = komrade_kernel::SessionId::from("a1b2c3d4");

    assert_eq!(
        route(Event::Inbox(InboxEvent::SessionChosen(session.clone()))),
        [Routed::Task(Effect::OpenSession { session })]
    );
}

#[test]
fn t_on_a_row_with_a_session_opens_that_session() {
    let mut hq = over_the_fixtures();
    let sessions = Input::Sessions(fixtures::sessions_at(morning()));
    hq.handle(sessions, morning());
    let in_session = hq
        .view()
        .inbox
        .groups
        .iter()
        .flat_map(|group| group.tiles())
        .find(|row| !row.sessions.is_empty())
        .map(|row| (row.id.clone(), row.sessions.first().map(|it| it.id.clone())))
        .expect("a row of the fixtures has a session");
    let (row, session) = in_session;
    hq.handle(
        Input::Command(Command::Inbox(InboxCommand::SelectRow { row })),
        morning(),
    );

    let command = hq.command_for("t").expect("T runs a command");
    let effects = hq.handle(Input::Command(command), morning());

    assert_eq!(
        effects,
        [Effect::OpenSession {
            session: session.unwrap()
        }]
    );
}

#[test]
fn no_key_is_bound_twice_where_the_keys_are() {
    let of_the_shell = komrade_hq_shell::KEYMAP.iter().map(|b| (b.key, b.focus));
    let of_the_inbox = komrade_hq_inbox::KEYMAP.iter().map(|b| (b.key, b.focus));
    let of_the_change = komrade_hq_change::KEYMAP.iter().map(|b| (b.key, b.focus));
    let bound: Vec<_> = of_the_shell
        .chain(of_the_inbox)
        .chain(of_the_change)
        .collect();
    for (at, key) in bound.iter().enumerate() {
        assert!(!bound[at + 1..].contains(key), "`{}` is bound twice", key.0);
    }
}

#[test]
fn the_hints_name_the_keys_that_move_before_the_keys_that_act() {
    let mut hq = over_the_fixtures();
    let main = komrade_hq_inbox::fixtures::changes()
        .into_iter()
        .find(|named| named.change.branch == "main")
        .expect("a row of the fixtures is on main")
        .row;
    in_the_inbox(&mut hq, InboxCommand::SelectRow { row: main });
    assert_eq!(
        caps(&hq),
        ["J", "K", "/", "⌘R"],
        "its row has no pull request"
    );

    in_the_inbox(&mut hq, InboxCommand::NextRow);
    assert_eq!(
        caps(&hq),
        ["J", "K", "/", "X", "⌘1", "⌥A", "⌘+", "⌘−", "⌘R"]
    );

    in_the_inbox(&mut hq, InboxCommand::OpenSearch);
    assert_eq!(caps(&hq), ["↵", "esc"]);

    in_the_inbox(
        &mut hq,
        InboxCommand::Search {
            query: "operations".to_owned(),
        },
    );
    in_the_inbox(&mut hq, InboxCommand::KeepSearch);
    assert_eq!(
        caps(&hq),
        [
            "J", "K", "/", "esc", "X", "⇧X", "⌘1", "⌥A", "⌘+", "⌘−", "⌘R"
        ]
    );
}

/// The first message of the stream of `change`, unread, with its pull request at `pushed` and a checkout at `local`.
fn unread_at(pushed: &str, local: &str) -> Box<komrade_hq_change::ChangeMessage> {
    let at = |commit: &str| komrade_review_client::HeadAt {
        commit: commit.to_owned(),
        at: morning(),
    };
    Box::new(StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: komrade_review_client::ChangeContent {
            heads: komrade_review_client::Heads {
                local: Some(at(local)),
                pushed: Some(at(pushed)),
            },
            state: Some(komrade_review_client::ReadState::Unread { new: None }),
            ..komrade_review_client::ChangeContent::default()
        },
    }))
}

#[test]
fn an_unread_change_is_marked_read_once_at_the_head_that_counts_when_i_select_its_row() {
    const PUSHED: &str = "1111111111111111111111111111111111111111";
    const LOCAL: &str = "2222222222222222222222222222222222222222";
    let mut hq = Hq::new();
    hq.handle(Input::Review(fixtures::snapshot()), morning());
    let named = hq
        .view()
        .inbox
        .groups
        .iter()
        .flat_map(|group| group.tiles())
        .find(|row| row.selected)
        .map(|row| row.id.clone())
        .and_then(|row| {
            komrade_hq_inbox::fixtures::changes()
                .into_iter()
                .find(|named| named.row == row)
        })
        .expect("the first unread row names a change");
    let change = named.change;
    let select = || {
        Input::Command(Command::Inbox(InboxCommand::SelectRow {
            row: named.row.clone(),
        }))
    };

    let shown = hq.handle(
        Input::Change {
            change: change.clone(),
            message: unread_at(PUSHED, LOCAL),
        },
        morning(),
    );
    let opened = hq.handle(select(), morning());
    let again = hq.handle(select(), morning());
    let said_again = hq.handle(
        Input::Change {
            change: change.clone(),
            message: unread_at(PUSHED, LOCAL),
        },
        noon(),
    );

    assert_eq!(shown, [], "the selection came to it by itself");
    assert_eq!(
        opened,
        [Effect::MarkRead {
            change,
            head: PUSHED.to_owned(),
        }]
    );
    assert_eq!(again, [], "an opening reads a change once");
    assert_eq!(said_again, []);
}

#[test]
fn counting_what_is_here_follows_both_streams_again_with_it_and_keeps_the_setting() {
    let mut hq = Hq::new();
    hq.handle(Input::Review(fixtures::snapshot()), morning());
    assert!(hq.view().inbox.strip.is_some(), "a row is selected");

    let effects = hq.handle(
        Input::Command(Command::Inbox(InboxCommand::CountUnread {
            counts: UnreadCounts::Here,
        })),
        noon(),
    );

    let here = UnreadCounts::Here;
    assert!(matches!(
        effects.as_slice(),
        [
            Effect::Follow { unread: UnreadCounts::Here },
            Effect::LookAt { change: Some(_), unread: UnreadCounts::Here },
            Effect::Keep(kept),
        ] if kept.display == DisplayOptions { unread_counts: here, ..DisplayOptions::default() }
    ));
    let settings = komrade_hq::settings::Settings {
        display: DisplayOptions {
            unread_counts: here,
            ..DisplayOptions::default()
        },
        change: ChangeOptions::default(),
    };
    let started = Hq::with_settings(settings);
    assert_eq!(started.view().inbox.display.options, settings.display);
}

#[test]
fn hiding_the_file_tree_and_showing_every_file_keep_every_setting_and_a_window_starts_on_them() {
    let mut hq = over_the_fixtures();
    hq.handle(
        Input::Command(Command::Inbox(InboxCommand::CountUnread {
            counts: UnreadCounts::Here,
        })),
        morning(),
    );

    let hidden = hq.handle(
        Input::Command(Command::Change(ChangeCommand::ToggleFileTree)),
        noon(),
    );
    let every = hq.handle(
        Input::Command(Command::Change(ChangeCommand::ToggleScope)),
        noon(),
    );

    let chosen = ChangeOptions {
        file_tree: FileTree::Hidden,
        scope: DiffScope::AllFiles,
        ..ChangeOptions::default()
    };
    let [Effect::Keep(after_the_tree)] = hidden.as_slice() else {
        panic!("the settings are kept, and not {hidden:?}");
    };
    assert_eq!(after_the_tree.change.file_tree, FileTree::Hidden);
    assert_eq!(
        after_the_tree.display.unread_counts,
        UnreadCounts::Here,
        "what Display options say is kept with it"
    );
    assert_eq!(every, [Effect::Keep(hq.settings())]);
    assert_eq!(hq.settings().change, chosen);

    let started = Hq::with_settings(hq.settings());
    assert_eq!(started.settings(), hq.settings());
    let ChangeView::Files(files) = hq.view().change else {
        panic!("the files of the selected row");
    };
    assert_eq!(files.options, chosen);
    assert!(files.code.whole().is_some());
}

#[test]
fn a_worktree_that_i_choose_is_adopted_and_selecting_it_then_reads_nothing() {
    let mut hq = Hq::new();
    let now = komrade_hq_inbox::fixtures::as_of();
    hq.handle(Input::Review(komrade_hq::hq::fixtures::snapshot()), now);
    let mut press = |key: &str| {
        let command = hq.command_for(key).expect("the key runs a command");
        hq.handle(Input::Command(command), now)
    };
    press("u");
    let asked = press("enter");
    let [Effect::AdoptWorktree { row, directory }] = asked.as_slice() else {
        panic!("the worktree is adopted, and nothing else: {asked:?}");
    };
    assert!(directory.starts_with("/work/platform/"), "{directory}");
    assert_eq!(hq.focus(), Focus::Commands);

    let effects = hq.handle(
        Input::Adoption {
            row: row.clone(),
            outcome: komrade_hq_inbox::AdoptionOutcome::OnlyShown,
        },
        now,
    );
    assert!(effects.contains(&Effect::ShowSelected), "{effects:?}");
    let reads = |effect: &Effect| matches!(effect, Effect::MarkRead { .. });
    assert!(!effects.iter().any(reads), "{effects:?}");
}

#[test]
fn a_workspace_of_two_repositories_marks_the_one_read_that_it_is_at_and_the_other_when_i_go_there()
{
    const HEAD: &str = "1111111111111111111111111111111111111111";
    let mut hq = Hq::new();
    let now = komrade_hq_inbox::fixtures::as_of();
    hq.handle(Input::Review(fixtures::snapshot()), now);
    let view = hq.view().inbox.clone();
    let mut tiles = view.groups.iter().flat_map(|group| group.tiles());
    let workspace = tiles
        .find(|tile| tile.lines.len() == 2)
        .expect("a workspace of two repositories");
    let named = komrade_hq_inbox::fixtures::changes();
    let change_of = |row: &RowId| {
        let mut named = named.iter();
        let named = named.find(|named| named.row == *row);
        named.expect("a repository names a change").change.clone()
    };
    let changes: Vec<ChangeRef> = workspace
        .lines
        .iter()
        .map(|line| change_of(&line.id))
        .collect();
    let row = workspace.id.clone();
    for change in &changes {
        let message = unread_at(HEAD, HEAD);
        let change = change.clone();
        let said = hq.handle(Input::Change { change, message }, now);
        assert_eq!(said, [], "nobody opened it");
    }

    let mut read_by = |command: InboxCommand| -> Vec<ChangeRef> {
        let effects = hq.handle(Input::Command(Command::Inbox(command)), now);
        let read = effects.into_iter().filter_map(|effect| match effect {
            Effect::MarkRead { change, .. } => Some(change),
            _ => None,
        });
        read.collect()
    };
    let first = read_by(InboxCommand::SelectRow { row: row.clone() });
    let again = read_by(InboxCommand::SelectRow { row });
    let second = read_by(InboxCommand::NextRepository);

    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(again, []);
    assert_eq!(second.len(), 1, "{second:?}");
    assert_ne!(first, second);
    assert!(changes.contains(&first[0]) && changes.contains(&second[0]));
}

/// A window over the fixtures with the toast of a refused adoption, and the row that was refused.
fn with_a_refusal() -> (Hq, RowId) {
    let mut hq = over_the_fixtures();
    press(&mut hq, "u");
    let asked = press(&mut hq, "enter");
    let [Effect::AdoptWorktree { row, .. }] = asked.as_slice() else {
        panic!("the worktree is adopted, and nothing else: {asked:?}");
    };
    let row = row.clone();
    refuse(&mut hq, &row);
    (hq, row)
}

fn refuse(hq: &mut Hq, row: &RowId) {
    let outcome = fixtures::Adopting::Refused.outcome().expect("a refusal");
    let row = row.clone();
    assert_eq!(hq.handle(Input::Adoption { row, outcome }, morning()), []);
}

fn press(hq: &mut Hq, key: &str) -> Vec<Effect> {
    let command = hq.command_for(key).expect("the key runs a command");
    hq.handle(Input::Command(command), morning())
}

#[test]
fn escape_closes_a_menu_and_the_search_before_it_dismisses_a_toast() {
    let (mut hq, _) = with_a_refusal();
    assert_eq!(hq.focus(), Focus::Commands, "a toast takes no keys");

    press(&mut hq, "u");
    press(&mut hq, "escape");
    assert_eq!(hq.view().inbox.not_adopted, None);
    assert_eq!(hq.view().toasts.len(), 1);

    let options = Command::Inbox(InboxCommand::ToggleDisplayOptions);
    hq.handle(Input::Command(options), morning());
    press(&mut hq, "escape");
    assert!(!hq.view().inbox.display.open);
    assert_eq!(hq.view().toasts.len(), 1);

    press(&mut hq, "/");
    press(&mut hq, "escape");
    assert_eq!(hq.view().inbox.search, None);
    assert_eq!(hq.view().toasts.len(), 1);

    press(&mut hq, "escape");
    assert_eq!(hq.view().toasts, []);
    assert_eq!(hq.command_for("escape"), None);
}

#[test]
fn the_button_of_a_refusal_copies_its_command_and_a_second_refusal_takes_its_place() {
    let (mut hq, row) = with_a_refusal();
    let shown = hq.view().toasts[0].clone();
    let copy = Command::Shell(ShellCommand::Toast {
        id: shown.id,
        command: ToastCommand::Copy,
    });
    let text = shown.toast.button.expect("a button").copies;
    assert_eq!(
        hq.handle(Input::Command(copy), morning()),
        [Effect::Copy { text }]
    );

    let again = InboxCommand::ChooseWorktree { row: row.clone() };
    press(&mut hq, "u");
    hq.handle(Input::Command(Command::Inbox(again)), morning());
    assert_eq!(hq.view().toasts, [], "it is tried again");
    refuse(&mut hq, &row);
    assert_eq!(hq.view().toasts.len(), 1);
}
