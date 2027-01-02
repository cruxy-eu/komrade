//! The app as one state: what one feature says reaches the others, as the window drives it.

use std::collections::{BTreeMap, BTreeSet};

use chrono::TimeDelta;
use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq::factories::{FactoriesCommand, FactoriesEvent};
use komrade_hq::fronts::{KEPT_AFTER, LeftInFront};
use komrade_hq::hq::{Command, Effect, Event, Hq, Input, Pressed, Routed, fixtures, route};
use komrade_hq::recent::RecentlyOpened;
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeOptions, ChangeView, CodePoint, DiffScope,
    DiffStyle, FOUND_AT_MOST, FileTree, Listing, MarksNote, MarksView, NotMarked, NotWritten,
    Press, Side, Subject, TreeRow, Write,
};
use komrade_hq_inbox::{
    AdditionOutcome, DisplayOptions, InboxCommand, InboxEvent, InboxInput, SelectedRow,
};
use komrade_hq_journal::JournalCommand;
use komrade_hq_mail::replies::{
    Outcome as AnswerOutcome, RepliesInput, ReplyCommand, RequestNumber, Standing,
};
use komrade_hq_mail::{MailCommand, MailInput, OpensAt};
use komrade_hq_questions::{
    AnswerIs, Holds, ItemId, Kept, Kind, LEAVES_AFTER, LogSaid, Look, NotKnown, QuestionText,
    QuestionsCommand, QuestionsInput,
};
use komrade_hq_shell::{
    Area, ChangeRef, Connection, CopyButton, EndsWithIt, Failure, FilePath, Focus, LayoutRequest,
    NEXT_KEY_WITHIN, Named, NewSession, Page, PaletteCommand, PaletteView, Panel,
    REFRESH_WITHOUT_FORGE_SHOWN_FOR, RESTS_AFTER, Refusal, RowId, Screen, SelectedBy, SessionName,
    SessionStart, ShellCommand, ShellInput, StartAnswer, StartedBy, Tab, TabCommand, TabsEvent,
    Timestamp, ToastButton, ToastCommand, UnreadCounts, Within, WorkspaceLayout, Zoom,
};
use komrade_hq_start::{Field, FirstSession, MenuOf, NoAnswer, Outcome, StartCommand, StartView};
use komrade_hq_terminal::{
    AttachId, Size, SizeWeight, StreamSaid, TerminalCommand, TerminalInput, WhenDown,
};
use komrade_kernel::{MessageId, Repository, SessionId, WorkspaceAddress};
use komrade_questions_api as api;
use komrade_review_client::{
    Adoption, Attachment, DraftError, Looked, Row, SourceKind, SourceStatus, StampKind, WrittenText,
};
use komrade_walkie_talkie_client::{MailText, Reaches};
use komrade_workspaces_api::{CloseTab, FileList, LayoutList, PaneTab};

fn morning() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn noon() -> Timestamp {
    "2026-01-01T12:00:00Z".parse().unwrap()
}

/// A window whose daemon keeps no layouts, so that it lays out the tabs itself.
fn that_lays_out_itself() -> Hq {
    let mut hq = Hq::new();
    let refused = Input::LayoutsRefused(Refusal::NotServed);
    assert_eq!(hq.handle(refused, morning()), []);
    hq
}

/// A window over the fixtures: their inbox, and what the changes of its rows hold.
fn over_the_fixtures() -> Hq {
    let mut hq = that_lays_out_itself();
    hq.handle(Input::Review(fixtures::snapshot()), morning());
    for said in fixtures::changes() {
        hq.handle(said, morning());
    }
    hq
}

/// `effects` without the ones that follow the files of worktrees, which have a test of their own.
fn but_for_the_files(effects: Vec<Effect>) -> Vec<Effect> {
    let others = effects.into_iter();
    others
        .filter(|effect| !matches!(effect, Effect::FollowFiles { .. }))
        .collect()
}

/// Runs a command of the inbox, and returns the changes that the tasks were told to look at, when they were told.
fn in_the_inbox(hq: &mut Hq, command: InboxCommand) -> Option<Vec<ChangeRef>> {
    let effects = hq.handle(Input::Command(Command::Inbox(command)), morning());
    let mut looked = None;
    for effect in effects {
        match effect {
            Effect::LookAt { changes, .. } => looked = Some(changes),
            // What I open is read, which has tests of its own.
            Effect::FollowFiles { .. } | Effect::MarkRead { .. } => {}
            other => panic!("a command of the inbox asks the tasks to look, and not {other:?}"),
        }
    }
    looked
}

fn in_the_change(hq: &mut Hq, command: ChangeCommand) {
    let mut effects = hq.handle(Input::Command(Command::Change(command)), morning());
    // What I open is read, which has tests of its own.
    effects.retain(|effect| !matches!(effect, Effect::MarkRead { .. }));
    assert_eq!(
        effects,
        [],
        "a command of the change asks nothing else of the tasks"
    );
}

/// How the stream of the first change of the selected row stands.
fn stream(hq: &Hq) -> Option<Connection> {
    let first = hq.view().streams.into_iter().next();
    first.map(|(_, connection)| connection)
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
        TreeRow::Folder(_) | TreeRow::Unchanged(_) => None,
    });
    last.expect("the change has a file")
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
    let codes = || BTreeMap::from([(its_change().repository, "w".parse().unwrap())]);
    let selected = |change: Option<ChangeRef>| {
        Event::Inbox(InboxEvent::Selected(Some(SelectedRow {
            row: login(),
            tile: login(),
            changes: change.iter().cloned().collect(),
            change: change.clone(),
            layout: WorkspaceLayout::HoldsWorktrees,
            worktrees: Vec::new(),
            codes: codes(),
            without_pull_request: change.iter().cloned().collect(),
            by: SelectedBy::Me,
        })))
    };
    let shown = |codes, subject: Subject, by, looked: Vec<ChangeRef>| {
        let without = looked.clone();
        let of_the_row = subject.row().cloned().map(|row| {
            Routed::Change(ChangeInput::Worktrees {
                row,
                layout: WorkspaceLayout::HoldsWorktrees,
                worktrees: Vec::new(),
            })
        });
        let shown = [
            Routed::Change(ChangeInput::Coded(codes)),
            Routed::Change(ChangeInput::WithoutPullRequest(without)),
            Routed::Change(ChangeInput::Show { subject, by }),
            Routed::Shell(ShellInput::Looked(looked)),
        ];
        of_the_row.into_iter().chain(shown).collect::<Vec<_>>()
    };

    assert_eq!(
        route(selected(Some(its_change()))),
        shown(
            codes(),
            Subject::one(login(), its_change()),
            SelectedBy::Me,
            vec![its_change()]
        )
    );
    assert_eq!(
        route(selected(None)),
        shown(
            BTreeMap::new(),
            Subject::Row { row: login() },
            SelectedBy::Me,
            Vec::new()
        )
    );
    assert_eq!(
        route(Event::Inbox(InboxEvent::Selected(None))),
        shown(
            BTreeMap::new(),
            Subject::Nothing,
            SelectedBy::Itself,
            Vec::new()
        )
    );
    // One repository of a workspace names no branch: what the others change is shown and followed.
    let without_a_branch = Event::Inbox(InboxEvent::Selected(Some(SelectedRow {
        row: login(),
        tile: login(),
        changes: vec![its_change()],
        change: None,
        layout: WorkspaceLayout::HoldsWorktrees,
        worktrees: Vec::new(),
        codes: codes(),
        without_pull_request: vec![its_change()],
        by: SelectedBy::Me,
    })));
    let the_others = Subject::Changes {
        row: login(),
        changes: vec![its_change()],
        at: None,
    };
    assert_eq!(
        route(without_a_branch),
        shown(codes(), the_others, SelectedBy::Me, vec![its_change()])
    );
}

#[test]
fn the_search_field_of_the_inbox_takes_the_keys_and_gives_them_back() {
    assert_eq!(
        route(Event::Inbox(InboxEvent::SearchEntered)),
        [
            Routed::Shell(ShellInput::Focused(Focus::Text)),
            Routed::Inbox(InboxInput::Typed),
        ]
    );
    assert_eq!(
        route(Event::Inbox(InboxEvent::SearchLeft)),
        [Routed::Shell(ShellInput::Focused(Focus::Commands))]
    );
    let asked = InboxEvent::PageAsked {
        page: Page::DISPLAY_OPTIONS,
        query: "retry".to_owned(),
    };
    assert_eq!(
        route(Event::Inbox(asked)),
        [Routed::Shell(ShellInput::Open {
            page: Page::DISPLAY_OPTIONS,
            query: "retry".to_owned(),
        })]
    );
}

#[test]
fn sources_that_say_how_current_they_are_answer_the_refresh_of_the_shell() {
    assert_eq!(
        route(Event::Inbox(InboxEvent::RefreshAnswered)),
        [Routed::Shell(ShellInput::RefreshAnswered)]
    );
}

#[test]
fn command_r_refreshes_review_and_wait_for_its_sources() {
    let mut hq = that_lays_out_itself();
    hq.handle(Input::Review(fixtures::snapshot()), morning());

    let command = hq.command_for("cmd-r").expect("⌘R runs a command");
    assert_eq!(command, Command::Shell(ShellCommand::Refresh));
    assert_eq!(hq.command_for("r"), None, "R alone is the seen mark");

    assert_eq!(
        hq.handle(Input::Command(command), noon()),
        [Effect::Refresh]
    );
    assert_eq!(
        hq.asking(noon()),
        Some("Asking…"),
        "no source of the fixtures is GitHub"
    );
    let over = noon() + REFRESH_WITHOUT_FORGE_SHOWN_FOR;
    assert_eq!(hq.asking(over), None, "nothing is waited for");

    let StreamMessage::Snapshot(mut answered) = fixtures::snapshot() else {
        panic!("the fixtures start with a snapshot");
    };
    for source in &mut answered.state.sources {
        source.status = komrade_review_client::SourceStatus::Current { at: noon() };
    }
    hq.handle(Input::Review(StreamMessage::Resync(answered)), noon());
    assert_eq!(hq.asking(noon()), None);
}

#[test]
fn the_files_of_the_worktrees_are_followed_while_they_are_listed() {
    let follows = |effects: Vec<Effect>| -> Vec<Vec<String>> {
        let of_files = effects.into_iter().filter_map(|effect| match effect {
            Effect::FollowFiles { worktrees } => Some(worktrees),
            _ => None,
        });
        of_files.collect()
    };
    let mut hq = that_lays_out_itself();
    let arrived = follows(hq.handle(Input::Review(fixtures::snapshot()), morning()));
    let worktree = "/work/acme/gadgets/operations".to_owned();
    assert_eq!(arrived, [vec![worktree.clone()]], "a session is in front");
    for said in fixtures::changes() {
        assert_eq!(follows(hq.handle(said, morning())), [] as [Vec<String>; 0]);
    }

    let followed = worktree.clone();
    let worktrees = vec![worktree];
    let said = fixtures::MadeUp::default().answers(Effect::FollowFiles { worktrees }, morning());
    for said in said {
        hq.handle(said, morning());
    }
    let unchanged = |hq: &Hq| {
        let mut rows = hq.view().side.tree.rows.iter();
        rows.any(|row| matches!(row, TreeRow::Unchanged(file) if file.name == "README.md"))
    };
    assert!(unchanged(&hq));

    let command = |hq: &mut Hq, command| hq.handle(Input::Command(command), morning());
    let changes = hq.command_for("cmd-shift-d").expect("a command");
    assert_eq!(follows(command(&mut hq, changes)), [Vec::<String>::new()]);
    assert!(
        !unchanged(&hq),
        "only what changed is listed beside Changes"
    );
    let listing = Command::Change(ChangeCommand::ToggleListing);
    assert_eq!(follows(command(&mut hq, listing)), [vec![followed]]);
    let hides = Command::Change(ChangeCommand::ToggleFileTree);
    assert_eq!(follows(command(&mut hq, hides)), [Vec::<String>::new()]);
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
    let mut hq = over_the_fixtures();
    assert_eq!(
        hq.command_for("cmd-c"),
        Some(Command::Terminal(TerminalCommand::Copy)),
        "a session is in front"
    );
    open_changes(&mut hq);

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
fn option_f_hides_and_shows_the_files_and_command_1_goes_to_the_first_tab() {
    let hq = over_the_fixtures();

    assert_eq!(
        hq.command_for("alt-f"),
        Some(Command::Change(ChangeCommand::ToggleFileTree))
    );
    let first_tab = ShellCommand::Tabs(TabCommand::GoToPlace(1));
    assert_eq!(hq.command_for("cmd-1"), Some(Command::Shell(first_tab)));
}

#[test]
fn a_window_that_opens_follows_each_of_its_streams_and_refreshes_when_it_comes_to_the_front_while_live()
 {
    let mut hq = Hq::new();

    assert_eq!(
        hq.handle(Input::WindowOpened, morning()),
        [
            Effect::Follow {
                unread: UnreadCounts::Pushed
            },
            Effect::FollowSessions,
            Effect::FollowFleet,
            Effect::FollowLayouts,
            Effect::FollowMail,
            Effect::FollowQuestions,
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
    assert_eq!(view.as_of, Some(noon()), "it was live until then");
}

#[test]
fn every_pull_request_of_the_fixtures_has_files_that_read_and_so_has_the_one_branch_without() {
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
    let mut without = 0;
    for (row, has_pull_request) in &rows {
        in_the_inbox(&mut hq, InboxCommand::SelectRow { row: row.clone() });
        match (hq.view().change, has_pull_request) {
            (ChangeView::Files(files), true) => assert!(files.count > 0, "`{row}` changes a file"),
            (ChangeView::Files(files), false) => {
                assert!(files.count > 0, "`{row}` changes a file");
                without += 1;
            }
            (ChangeView::NoBase | ChangeView::NoBranch, false) => {}
            (change, _) => panic!("`{row}` shows {change:?}"),
        }
    }
    assert_eq!(without, 1);
}

#[test]
fn the_tasks_look_at_the_change_of_the_selected_row_and_at_none_when_no_row_is_selected() {
    let mut hq = that_lays_out_itself();
    let changes = komrade_hq_inbox::fixtures::changes();
    let named = |branch: &str| {
        changes
            .iter()
            .find(|named| named.change.branch == branch)
            .expect("a row of the fixtures names the branch")
    };
    let (first, second) = (named("feature/api/operations"), named("main"));

    // The first row of the inbox, the item that changed last, is selected as soon as there is one.
    let arrived = but_for_the_files(hq.handle(Input::Review(fixtures::snapshot()), morning()));
    assert_eq!(
        arrived,
        [Effect::LookAt {
            changes: vec![first.change.clone()],
            unread: UnreadCounts::Pushed,
        }]
    );
    assert_eq!(hq.view().change, &ChangeView::Waiting);
    assert_eq!(stream(&hq), Some(Connection::Connecting));

    let select =
        |hq: &mut Hq, row: &RowId| in_the_inbox(hq, InboxCommand::SelectRow { row: row.clone() });
    assert_eq!(
        select(&mut hq, &first.row),
        None,
        "the same row is the same look"
    );
    assert_eq!(
        select(&mut hq, &second.row),
        Some(vec![second.change.clone()])
    );

    // An inbox with no row has no selection, and the window looks at no change.
    let empty = StreamMessage::Resync(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(2),
        state: komrade_review_client::Inbox::default(),
    });
    assert_eq!(
        but_for_the_files(hq.handle(Input::Review(empty), noon())),
        [Effect::LookAt {
            changes: Vec::new(),
            unread: UnreadCounts::Pushed,
        }]
    );
    assert_eq!(hq.view().change, &ChangeView::NoSelection);
}

#[test]
fn what_the_stream_of_the_looked_at_change_brings_is_shown_and_says_how_that_stream_stands() {
    let mut hq = that_lays_out_itself();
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
    assert_eq!(stream(&hq), Some(Connection::Connecting));

    let content = Input::Change {
        change: change.clone(),
        message: Box::new(said.message),
    };
    assert_eq!(but_for_the_files(hq.handle(content, noon())), []);
    let view = hq.view();
    assert!(matches!(view.change, ChangeView::Files(_)));
    assert_eq!(stream(&hq), Some(Connection::Live));

    // A stream that ends by itself is opened again, and one of a change that review does not know is not.
    let ended = Input::ChangeEnded {
        change: change.clone(),
    };
    assert_eq!(
        hq.handle(ended, noon()),
        [Effect::LookAt {
            changes: vec![change.clone()],
            unread: UnreadCounts::Pushed,
        }]
    );
    assert_eq!(stream(&hq), Some(Connection::Connecting));
    let not_known = Input::ChangeRefused {
        change,
        refusal: Refusal::NotKnown,
    };
    assert_eq!(hq.handle(not_known, noon()), []);
    assert_eq!(stream(&hq), Some(Connection::NotKnown));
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
    assert_eq!(hq.command_for("x"), None, "a session is in front");
    open_changes(&mut hq);
    press(&mut hq, "cmd-l");
    assert_eq!(hq.focus(), Focus::Commands);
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
    let refused = Input::SessionsRefused(Refusal::Unreachable);
    assert_eq!(hq.handle(refused, noon()), []);
    assert!(
        !hq.view().inbox.agents.is_empty(),
        "it may be back in a moment"
    );
    let refused = Input::SessionsRefused(Refusal::NotServed);
    assert_eq!(hq.handle(refused, noon()), []);
    assert!(
        hq.view().inbox.agents.is_empty(),
        "no agent is known any more"
    );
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

/// Opens Changes of the selected workspace, as I do when I want to see them.
fn open_changes(hq: &mut Hq) -> Vec<Effect> {
    let effects = press(hq, "cmd-shift-d");
    assert_eq!(hq.view().tabs.front(), Some(&Tab::Changes));
    effects
}

/// The session of the workspace that the fixtures have selected.
fn first_session() -> SessionId {
    SessionId::from("a1b2c3d4")
}

/// A second session, which some tests put in that workspace.
fn another_session() -> SessionId {
    SessionId::from("b2c3d4e5")
}

/// The window has room for the terminal of each of them.
fn has_room(hq: &mut Hq) {
    let size = Size::new(90, 30).unwrap();
    for session in [first_session(), another_session()] {
        let resized = TerminalInput::Resized { session, size };
        let resized = hq.handle(Input::Terminal(resized), morning());
        assert_eq!(resized, [], "nothing is attached to yet");
    }
}

/// Lets the time pass that a session is in front before it is attached to, and returns that attach.
fn attached(hq: &mut Hq, session: &SessionId) -> AttachId {
    let at = hq.wakes_at().expect("the session will be attached to");
    let effects = hq.handle(Input::TimePassed, at);
    let [
        Effect::Attach {
            attach,
            session: of,
            weight: SizeWeight::Decides,
            when_down: WhenDown::SaysSo,
            ..
        },
    ] = effects.as_slice()
    else {
        panic!("the session in front is attached to: {effects:?}");
    };
    assert_eq!(of, session);
    *attach
}

/// `hq` over a daemon that keeps the layouts and has none yet, with the workspace `platform/login` open: it has the first
/// session and another one.
fn over_kept_layouts(mut hq: Hq) -> Hq {
    let layouts = StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::INITIAL,
        state: LayoutList::default(),
    });
    hq.handle(Input::Layouts(layouts), morning());
    let StreamMessage::Snapshot(mut snapshot) = with_another_session(&another_session()) else {
        panic!("the fixtures are a snapshot");
    };
    let is_the_first =
        |it: &Attachment| matches!(it, Attachment::Session { id, .. } if *id == first_session());
    let rows = snapshot.state.groups.iter_mut().flat_map(|it| &mut it.rows);
    let row = rows
        .into_iter()
        .find(|row| row.attachments.iter().any(is_the_first));
    let row = row.expect("a workspace has the first session");
    row.adoption = None;
    row.full_title = Some("platform/login".to_owned());
    hq.handle(Input::Review(StreamMessage::Snapshot(snapshot)), morning());
    hq
}

#[test]
fn a_tab_that_i_close_is_closed_by_the_daemon_that_keeps_the_layouts() {
    let mut hq = over_kept_layouts(Hq::new());
    let close = Command::Shell(ShellCommand::Tabs(TabCommand::CloseFront));
    let effects = hq.handle(Input::Command(close), morning());
    let request = LayoutRequest::Close(CloseTab {
        workspace: "platform/login".parse().unwrap(),
        sessions: vec![first_session(), another_session()],
        tab: PaneTab::Session {
            id: first_session(),
        },
    });
    assert!(
        effects.contains(&Effect::ChangeLayout(request.clone())),
        "{effects:?}"
    );
    assert_eq!(
        route(Event::Tabs(TabsEvent::LayoutAsked(request.clone()))),
        [Routed::Task(Effect::ChangeLayout(request))]
    );
}

#[test]
fn t_opens_a_session_again_after_i_closed_every_tab_of_a_worktree_that_nobody_adopted() {
    let mut hq = Hq::new();
    let layouts = StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::INITIAL,
        state: LayoutList::default(),
    });
    hq.handle(Input::Layouts(layouts), morning());
    let StreamMessage::Snapshot(mut snapshot) = with_another_session(&another_session()) else {
        panic!("the fixtures are a snapshot");
    };
    let is_the_first =
        |it: &Attachment| matches!(it, Attachment::Session { id, .. } if *id == first_session());
    let mut rows = snapshot.state.groups.iter_mut().flat_map(|it| &mut it.rows);
    let row = rows.find(|row| row.attachments.iter().any(is_the_first));
    row.expect("a workspace has the first session").adoption = Some(Adoption::NotAdopted);
    hq.handle(Input::Review(StreamMessage::Snapshot(snapshot)), morning());
    press(&mut hq, "cmd-w");
    press(&mut hq, "cmd-w");
    assert_eq!(hq.view().tabs.front(), None);

    press(&mut hq, "t");
    let first = Tab::Session(first_session());
    assert_eq!(hq.view().tabs.front(), Some(&first));
    assert_eq!(hq.focus(), Focus::Session);
}

#[test]
fn the_tab_that_i_left_in_front_is_kept_once_i_stay_there_and_is_in_front_again_in_the_next_window()
{
    let mut hq = over_kept_layouts(Hq::new());
    assert_eq!(hq.closes(), None, "I went to no tab");
    press(&mut hq, "cmd-2");
    let kept = hq.handle(Input::TimePassed, morning() + KEPT_AFTER);
    let kept = kept.into_iter().find_map(|effect| match effect {
        Effect::KeepInFront(left) => Some(left),
        _ => None,
    });
    let left = kept.expect("what is in front is kept");
    assert_eq!(hq.closes(), None, "it is kept already");

    let mut next = over_kept_layouts(Hq::new().with_in_front(left));
    let another = Tab::Session(another_session());
    assert_eq!(next.view().tabs.front(), Some(&another));

    // A window that closes at once still keeps where I went.
    press(&mut next, "cmd-1");
    let left: LeftInFront = next.closes().expect("that is something else");
    let last = over_kept_layouts(Hq::new().with_in_front(left));
    let first = Tab::Session(first_session());
    assert_eq!(last.view().tabs.front(), Some(&first));
}

#[test]
fn choosing_a_session_or_what_a_row_changes_goes_to_its_tab() {
    let session = first_session();
    let goes_to = |tab| {
        let command = ShellCommand::Tabs(TabCommand::GoTo(tab));
        [Routed::Shell(ShellInput::Command(command))]
    };

    assert_eq!(
        route(Event::Inbox(InboxEvent::SessionChosen(session.clone()))),
        goes_to(Tab::Session(session))
    );
    assert_eq!(
        route(Event::Inbox(InboxEvent::ChangesChosen)),
        goes_to(Tab::Changes)
    );
    assert_eq!(
        route(Event::Change(ChangeEvent::FileChosen)),
        goes_to(Tab::Changes)
    );
}

#[test]
fn t_goes_into_the_session_and_closing_its_tab_lets_go_of_the_terminal() {
    let mut hq = over_the_fixtures();
    has_room(&mut hq);
    let session = first_session();
    let attach = attached(&mut hq, &session);
    let opened = TerminalInput::Stream {
        attach,
        said: StreamSaid::Opened,
    };
    assert_eq!(hq.handle(Input::Terminal(opened), morning()), []);

    assert_eq!(press(&mut hq, "t"), []);
    assert_eq!(hq.focus(), Focus::Session);
    for key in ["j", "x", "escape", "enter", "\\", "?"] {
        assert_eq!(hq.command_for(key), None, "{key} is the session's");
    }
    let text = "j".to_owned();
    assert_eq!(
        hq.handle(Input::Terminal(TerminalInput::Typed { text }), morning()),
        [Effect::Write {
            attach,
            bytes: b"j".to_vec()
        }]
    );
    assert_eq!(press(&mut hq, "cmd-v"), [Effect::Paste]);

    press(&mut hq, "cmd-l");
    assert_eq!(hq.focus(), Focus::Commands);
    press(&mut hq, "cmd-1");
    assert_eq!(hq.focus(), Focus::Session);
    assert_eq!(press(&mut hq, "cmd-w"), [Effect::Detach { attach }]);
    assert_eq!(hq.view().tabs.front(), None);
    assert_eq!(hq.view().terminals.in_sight, []);
    assert_eq!(hq.focus(), Focus::Commands, "no tab is left");

    press(&mut hq, "t");
    has_room(&mut hq);
    assert_ne!(attached(&mut hq, &session), attach);
}

/// The fixtures, in which the workspace that is selected has this session too.
fn with_another_session(id: &SessionId) -> komrade_hq_inbox::InboxMessage {
    fn row_with<'a>(rows: &'a mut [Row], session: &SessionId) -> Option<&'a mut Row> {
        rows.iter_mut().find_map(|row| {
            let has_it = row.attachments.iter().any(|it| match it {
                Attachment::Session { id, .. } => id == session,
                _ => false,
            });
            match has_it {
                true => Some(row),
                false => row_with(&mut row.children, session),
            }
        })
    }
    let StreamMessage::Snapshot(mut snapshot) = fixtures::snapshot() else {
        panic!("the fixtures are a snapshot");
    };
    let mut groups = snapshot.state.groups.iter_mut();
    let row = groups
        .find_map(|group| row_with(&mut group.rows, &first_session()))
        .expect("a workspace has the session");
    row.attachments.push(Attachment::Session {
        id: id.clone(),
        name: Some("another".to_owned()),
    });
    StreamMessage::Snapshot(snapshot)
}

fn says(attach: AttachId, said: StreamSaid) -> Input {
    Input::Terminal(TerminalInput::Stream { attach, said })
}

/// Types `text`, and returns where it goes.
fn typed_to(hq: &mut Hq, text: &str) -> Option<AttachId> {
    let text = text.to_owned();
    let effects = hq.handle(Input::Terminal(TerminalInput::Typed { text }), morning());
    match effects.as_slice() {
        [] => None,
        [Effect::Write { attach, .. }] => Some(*attach),
        other => panic!("what I type is written, and not {other:?}"),
    }
}

#[test]
fn what_i_type_right_after_going_to_another_session_goes_there_and_only_that_one_is_in_sight() {
    let another = another_session();
    let mut hq = that_lays_out_itself();
    hq.handle(Input::Review(with_another_session(&another)), morning());
    has_room(&mut hq);
    let first = attached(&mut hq, &first_session());
    hq.handle(says(first, StreamSaid::Opened), morning());

    press(&mut hq, "cmd-2");
    assert_eq!(typed_to(&mut hq, "a"), None, "it is not attached to yet");
    let second = attached(&mut hq, &another);
    hq.handle(says(second, StreamSaid::Opened), morning());
    assert_eq!(typed_to(&mut hq, "b"), Some(second));
    press(&mut hq, "cmd-1");
    assert_eq!(typed_to(&mut hq, "c"), Some(first));
    press(&mut hq, "cmd-2");
    assert_eq!(typed_to(&mut hq, "d"), Some(second));

    let writes = |attach| says(attach, StreamSaid::Bytes(b"$ ".to_vec()));
    assert!(hq.is_in_sight(&writes(second)));
    assert!(!hq.is_in_sight(&writes(first)));
    open_changes(&mut hq);
    assert!(!hq.is_in_sight(&writes(second)));
}

#[test]
fn a_workspace_that_ended_takes_its_tabs_its_terminal_and_the_keys_out_of_the_main_area() {
    let mut hq = over_the_fixtures();
    has_room(&mut hq);
    let attach = attached(&mut hq, &first_session());
    hq.handle(says(attach, StreamSaid::Opened), morning());
    press(&mut hq, "t");
    assert_eq!(hq.focus(), Focus::Session);

    let StreamMessage::Snapshot(mut snapshot) = fixtures::snapshot() else {
        panic!("the fixtures are a snapshot");
    };
    let is_its_session =
        |it: &Attachment| matches!(it, Attachment::Session { id, .. } if *id == first_session());
    for group in &mut snapshot.state.groups {
        let rows = &mut group.rows;
        rows.retain(|row| !row.attachments.iter().any(is_its_session));
    }
    let without = Input::Review(StreamMessage::Snapshot(snapshot));
    let mut effects = hq.handle(without, morning());
    for _ in 0..10 {
        let Some(at) = hq.wakes_at() else { break };
        effects.extend(hq.handle(Input::TimePassed, at));
    }

    assert!(effects.contains(&Effect::Detach { attach }), "{effects:?}");
    let its_tab = Tab::Session(first_session());
    assert_ne!(hq.view().tabs.front(), Some(&its_tab));
    assert_eq!(
        hq.focus(),
        Focus::Commands,
        "what I type reaches no session"
    );
}

/// The first session with the keys, and another one beside it. The last thing I did was to type in it, at `morning`.
fn typing_beside_another_session() -> Hq {
    let another = another_session();
    let mut hq = that_lays_out_itself();
    hq.handle(Input::Review(with_another_session(&another)), morning());
    has_room(&mut hq);
    let first = attached(&mut hq, &first_session());
    hq.handle(says(first, StreamSaid::Opened), morning());
    press(&mut hq, "cmd-1");
    assert_eq!(typed_to(&mut hq, "a"), Some(first));
    hq
}

fn without_the_first(rows: &mut [Row]) {
    let is_first =
        |it: &Attachment| matches!(it, Attachment::Session { id, .. } if *id == first_session());
    for row in rows {
        row.attachments.retain(|it| !is_first(it));
        without_the_first(&mut row.children);
    }
}

/// The first session is over at `now`, and the other one has its place.
fn first_session_ends(hq: &mut Hq, now: Timestamp) {
    let StreamMessage::Snapshot(mut sessions) = fixtures::sessions_at(morning()) else {
        panic!("it is a snapshot");
    };
    sessions
        .state
        .sessions
        .retain(|it| it.id != first_session());
    hq.handle(Input::Sessions(StreamMessage::Snapshot(sessions)), now);
    let StreamMessage::Snapshot(mut snapshot) = with_another_session(&another_session()) else {
        panic!("it is a snapshot");
    };
    snapshot.revision = snapshot.revision.next();
    for group in &mut snapshot.state.groups {
        without_the_first(&mut group.rows);
    }
    hq.handle(Input::Review(StreamMessage::Snapshot(snapshot)), now);
    assert_eq!(hq.focus(), Focus::Commands);
    assert_eq!(
        hq.view().tabs.front(),
        Some(&Tab::Session(another_session()))
    );
}

fn after(millis: i64) -> Timestamp {
    morning() + TimeDelta::milliseconds(millis)
}

#[test]
fn the_rest_of_a_line_runs_nothing_when_its_session_ends_and_after_a_pause_a_key_is_a_command() {
    let mut hq = typing_beside_another_session();
    first_session_ends(&mut hq, after(200));

    // The line goes on for longer than a pause is.
    let line = ["t", "h", "e", "space", "n", "/", "shift-g", "j", "enter"];
    let mut now = after(200);
    for key in line {
        now += TimeDelta::milliseconds(400);
        assert_eq!(hq.key(key, now), Pressed::Done, "{key}");
    }
    now += TimeDelta::milliseconds(400);
    assert_eq!(hq.held("j", now), Pressed::Done, "I hold it down");
    assert_eq!(hq.focus(), Focus::Commands);

    now += TimeDelta::milliseconds(1100);
    assert!(matches!(hq.key("t", now), Pressed::Runs(_)));
}

#[test]
fn the_rest_of_a_line_runs_nothing_when_the_workspace_of_its_session_goes() {
    let mut hq = typing_beside_another_session();
    let StreamMessage::Snapshot(mut without) = with_another_session(&another_session()) else {
        panic!("it is a snapshot");
    };
    without.state.groups.clear();
    hq.handle(Input::Review(StreamMessage::Snapshot(without)), after(100));
    let mut gone_at = after(100);
    while hq.focus() == Focus::Session {
        gone_at = hq.wakes_at().expect("it is gone some time");
        hq.handle(Input::TimePassed, gone_at);
    }
    let next = gone_at + TimeDelta::milliseconds(100);
    assert!(next <= after(1000), "I type on: {next}");
    for key in ["n", "u", "enter"] {
        assert_eq!(hq.key(key, next), Pressed::Done, "{key}");
    }
}

#[test]
fn what_i_type_in_the_search_right_after_a_click_out_of_the_session_is_not_of_its_line() {
    let mut hq = typing_beside_another_session();
    // The click itself says nothing: the first letter does.
    let query = "f".to_owned();
    let search = Input::Command(Command::Inbox(InboxCommand::Search { query }));
    hq.handle(search, after(300));
    assert_eq!(hq.focus(), Focus::Text);
    for key in ["i", "x"] {
        assert_eq!(
            hq.key(key, after(400)),
            Pressed::Nothing,
            "the field has it"
        );
    }
}

#[test]
fn what_the_view_says_by_itself_does_not_end_the_line() {
    let safehouse = "sh-7f3a9c-813".parse();
    let said = [
        Command::Change(ChangeCommand::WholeInSight { changes: vec![] }),
        Command::Change(ChangeCommand::InView {
            path: FilePath::new("src/lib.rs"),
        }),
        Command::Change(ChangeCommand::ChangeInView {
            change: ChangeRef {
                repository: "example.com/acme/widgets".parse().unwrap(),
                branch: "feature/one".to_owned(),
            },
        }),
        Command::Mail(MailCommand::InView {
            safehouse: safehouse.expect("it is an ID"),
            up_to: None,
            whole: BTreeSet::new(),
        }),
    ];
    for command in said {
        let mut hq = typing_beside_another_session();
        first_session_ends(&mut hq, after(200));
        hq.handle(Input::Command(command.clone()), after(250));
        assert_eq!(hq.key("n", after(300)), Pressed::Done, "{command:?}");
    }
}

#[test]
fn the_mouse_on_a_toast_does_not_end_the_line_and_a_press_on_it_does() {
    for (command, pressed) in [
        (ToastCommand::Hold, Pressed::Done),
        (ToastCommand::Release, Pressed::Done),
        (
            ToastCommand::Dismiss,
            Pressed::Runs(Command::Inbox(InboxCommand::StartWork)),
        ),
    ] {
        let mut hq = typing_beside_another_session();
        let session = named("claude");
        let answer = Err(Failure::NotDone {
            reason: "no".to_owned(),
        });
        hq.handle(Input::TerminalAnswered { session, answer }, after(100));
        let id = hq.view().toasts[0].id;
        first_session_ends(&mut hq, after(200));
        let toast = ShellCommand::Toast { id, command };
        hq.handle(Input::Command(Command::Shell(toast)), after(250));
        assert_eq!(hq.key("n", after(300)), pressed, "{command:?}");
    }
}

#[test]
fn a_key_after_a_session_that_ended_while_i_typed_nothing_is_a_command_at_once() {
    let mut hq = typing_beside_another_session();
    first_session_ends(&mut hq, after(3000));
    assert!(matches!(hq.key("t", after(3100)), Pressed::Runs(_)));
}

#[test]
fn a_chord_works_while_i_type_on_and_what_i_press_after_it_is_a_command() {
    let mut hq = typing_beside_another_session();
    first_session_ends(&mut hq, after(200));
    assert_eq!(hq.key("t", after(300)), Pressed::Done);

    let Pressed::Runs(command) = hq.key("cmd-l", after(400)) else {
        panic!("it goes to the list");
    };
    hq.handle(Input::Command(command), after(400));
    assert!(matches!(hq.key("t", after(500)), Pressed::Runs(_)));
}

#[test]
fn a_key_right_after_i_left_the_session_myself_is_a_command() {
    let mut hq = typing_beside_another_session();
    press(&mut hq, "cmd-l");
    assert_eq!(hq.focus(), Focus::Commands);
    assert!(matches!(hq.key("j", after(100)), Pressed::Runs(_)));
}

#[test]
fn a_daemon_that_starts_again_leaves_the_keys_in_the_session() {
    let mut hq = over_the_fixtures();
    has_room(&mut hq);
    let attach = attached(&mut hq, &first_session());
    hq.handle(says(attach, StreamSaid::Opened), morning());
    press(&mut hq, "t");
    let StreamMessage::Snapshot(fixture) = fixtures::snapshot() else {
        panic!("the fixtures are a snapshot");
    };
    let another_run = RunId::from_random_bits(7);
    let mut without_rows = Snapshot {
        run: another_run,
        ..fixture.clone()
    };
    without_rows.state.groups.clear();
    for source in &mut without_rows.state.sources {
        source.status = SourceStatus::Waiting;
        source.kind = match source.kind {
            SourceKind::Rows { .. } => SourceKind::Rows {
                looked: Looked::NotEverywhere,
            },
            other @ (SourceKind::Forge | SourceKind::Unknown) => other,
        };
    }
    let with_rows = Snapshot {
        run: another_run,
        ..fixture
    };

    for snapshot in [without_rows, with_rows] {
        let effects = hq.handle(Input::Review(StreamMessage::Snapshot(snapshot)), noon());
        let lets_go = |effect: &Effect| matches!(effect, Effect::Detach { .. });
        assert!(!effects.iter().any(lets_go));
        assert_eq!(hq.focus(), Focus::Session);
        assert_eq!(hq.command_for("j"), None, "it is the session's");
        assert_eq!(typed_to(&mut hq, "j"), Some(attach));
    }
}

#[test]
fn a_session_opens_in_my_terminal_when_i_ask_for_that() {
    let mut hq = over_the_fixtures();
    let command = ShellCommand::Tabs(TabCommand::OpenInMyTerminal);

    assert_eq!(
        hq.handle(Input::Command(Command::Shell(command)), morning()),
        [Effect::OpenSession {
            session: named("gadgets/operations")
        }]
    );
}

/// The first session, by what it is called.
fn named(name: &str) -> SessionName {
    SessionName {
        id: first_session(),
        name: name.to_owned(),
        started_by: StartedBy::NotKnown,
    }
}

#[test]
fn the_plus_has_what_can_be_opened_with_how_it_stands_and_a_search_finds_it() {
    let mut hq = over_the_fixtures();
    press(&mut hq, "t");
    // Nobody said yet that komrade started it, so it only loses its tab.
    press(&mut hq, "cmd-w");
    let sessions = Input::Sessions(fixtures::sessions_at(morning()));
    hq.handle(sessions, morning());

    press(&mut hq, "cmd-t");
    let lines = palette(&hq).lines.iter();
    let lines: Vec<_> = lines
        .map(|it| (it.title.as_str(), it.right.as_str()))
        .collect();
    assert_eq!(lines[0], ("gadgets/operations", "works"));
    assert_eq!(lines[1], ("Claude", ""));
    assert_eq!(lines[2], ("Plain shell", ""));
    assert_eq!(lines[3].0, "Changes");
    assert!(lines[3].1.ends_with(" files"), "{lines:?}");
    let last = lines.len() - 1;
    press(&mut hq, "up");
    assert_eq!(palette(&hq).at, Some(last), "around the ends");

    typed(&mut hq, "new shell");
    assert_eq!(under(&hq, "New session"), ["Plain shell"]);
    let effects = press(&mut hq, "enter");
    let [Effect::StartInTabs(start)] = effects.as_slice() else {
        panic!("a shell is started, and nothing else: {effects:?}");
    };
    assert!(start.directory.starts_with("/work/"), "{start:?}");
    assert_eq!(hq.view().palette, None);

    press(&mut hq, "cmd-t");
    press(&mut hq, "cmd-k");
    assert_eq!(palette(&hq).page, Page::EVERYTHING);
}

#[test]
fn closing_the_tab_of_a_session_that_the_daemon_lists_asks_what_ends_with_it() {
    let mut hq = over_the_fixtures();
    let sessions = Input::Sessions(fixtures::sessions_at(morning()));
    hq.handle(sessions, morning());
    press(&mut hq, "t");
    let offers = |hq: &mut Hq, title: &str| {
        press(hq, "cmd-k");
        typed(hq, title);
        let has = palette(hq).lines.iter().any(|it| it.title == title);
        press(hq, "escape");
        has
    };
    assert!(!offers(&mut hq, "Close the tab"));
    assert!(offers(&mut hq, "End the session…"));

    let effects = press(&mut hq, "cmd-w");
    let [Effect::AskWhatEnds { session }] = effects.as_slice() else {
        panic!("it only asks: {effects:?}");
    };
    assert_eq!(session.id, first_session());
    assert!(hq.view().tabs.front().is_some());
    let in_its_card = |hq: &Hq| {
        let view = hq.view();
        let tiles = view.inbox.groups.iter().flat_map(|group| group.tiles());
        let mut lines = tiles.flat_map(|tile| tile.sessions.iter().map(move |it| (tile, it)));
        let line = lines.find(|(_, it)| it.id == first_session());
        line.map(|(tile, _)| tile.id.clone())
    };
    let row = in_its_card(&hq).expect("its card has a line for it");
    let ends = EndsWithIt::Nothing;
    let session = session.clone();
    let closes = Input::Closes {
        session: session.clone(),
        ends,
    };
    let effects = hq.handle(closes, morning());
    assert_eq!(in_its_card(&hq), None, "it goes at once");
    // I pressed the line just before it went.
    let front = hq.view().tabs.front().cloned();
    let late = InboxCommand::GoToSession {
        row,
        session: first_session(),
    };
    hq.handle(Input::Command(Command::Inbox(late)), morning());
    assert_eq!(hq.view().tabs.front(), front.as_ref(), "it has ended");
    assert!(
        effects
            .iter()
            .any(|it| matches!(it, Effect::EndSession { .. })),
        "{effects:?}"
    );

    let changes = ShellCommand::Tabs(TabCommand::GoTo(Tab::Changes));
    hq.handle(Input::Command(Command::Shell(changes)), morning());
    assert!(offers(&mut hq, "Close the tab"));
    press(&mut hq, "cmd-w");
    assert_eq!(hq.view().tabs.front(), None);

    let reason = "no server".to_owned();
    let answer = Err(Failure::NotDone { reason });
    hq.handle(Input::EndAnswered { session, answer }, morning());
    assert!(in_its_card(&hq).is_some(), "it did not end");
}

#[test]
fn a_session_that_i_end_is_asked_about_and_let_go_of() {
    let mut hq = over_the_fixtures();
    has_room(&mut hq);
    let attach = attached(&mut hq, &first_session());
    hq.handle(says(attach, StreamSaid::Opened), morning());
    press(&mut hq, "t");
    let ask = Command::Shell(ShellCommand::AskToEnd);
    assert_eq!(hq.handle(Input::Command(ask), morning()), []);
    assert_eq!(hq.command_for("j"), None, "the menu has the keys");
    let effects = press(&mut hq, "enter");
    assert!(effects.contains(&Effect::Detach { attach }), "{effects:?}");
    let end = effects
        .iter()
        .find(|it| matches!(it, Effect::EndSession { .. }));
    assert!(end.is_some(), "{effects:?}");
    assert_eq!(hq.focus(), Focus::Commands);

    answered(&mut hq, effects, &fixtures::MadeUp::default());
    let toasts = hq.view().toasts;
    assert_eq!(toasts.len(), 1, "the fixtures end nothing");
    let shown = hq.view().tabs;
    let mine = shown.mine().expect("there is a pane");
    assert_eq!(mine.tabs.len(), 1, "it has its tab again");
}

/// The fixtures, with the workspace `gadgets/login` next to the one that is selected, and `session` in it.
fn with_the_new_workspace(session: &SessionId) -> komrade_hq_inbox::InboxMessage {
    let StreamMessage::Snapshot(mut snapshot) = fixtures::snapshot() else {
        panic!("the fixtures are a snapshot");
    };
    let rows = &mut snapshot.state.groups[0].rows;
    let path = "/work/gadgets/login".to_owned();
    let login = Row {
        id: format!("worktree:{path}"),
        title: "login".to_owned(),
        full_title: Some("gadgets/login".to_owned()),
        folders: Vec::new(),
        adoption: None,
        attachments: vec![
            Attachment::Worktree { path },
            Attachment::Session {
                id: session.clone(),
                name: Some("gadgets/login/terminal".to_owned()),
            },
        ],
        children: Vec::new(),
        ..rows[0].clone()
    };
    rows.push(login);
    StreamMessage::Snapshot(snapshot)
}

#[test]
fn the_first_session_of_a_new_workspace_is_in_front_with_the_keys_once_the_list_has_it() {
    let session = SessionId::from("b2c3d4e5");
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Meanwhile {
        Waits,
        ClosesTheDialog,
        TypesInAnother,
    }
    for meanwhile in [
        Meanwhile::Waits,
        Meanwhile::ClosesTheDialog,
        Meanwhile::TypesInAnother,
    ] {
        let mut hq = over_the_fixtures();
        let made_up = fixtures::MadeUp::default();
        // From the session in front, so that the keys are there again once the dialog closes.
        press(&mut hq, "t");
        let effects = press(&mut hq, "cmd-n");
        answered(&mut hq, effects, &made_up);
        type_a_name(&mut hq, "login", &made_up);
        let effects = press(&mut hq, "cmd-enter");
        let [Effect::StartWorkspace { question, .. }] = effects.as_slice() else {
            panic!("a workspace is made: {effects:?}");
        };
        if meanwhile == Meanwhile::ClosesTheDialog {
            press(&mut hq, "escape");
        }
        let before = open(&hq);
        let outcome = Outcome::Made {
            workspace: "gadgets/login".parse().unwrap(),
            session: Some(session.clone()),
        };
        let question = *question;
        let made = Input::WorkStarted { question, outcome };
        assert_eq!(hq.handle(made, morning()), []);
        assert_eq!(open(&hq), before);
        if meanwhile == Meanwhile::TypesInAnother {
            assert_eq!(hq.focus(), Focus::Session);
            typed_to(&mut hq, "y");
        }
        let focus = hq.focus();

        hq.handle(Input::Review(with_the_new_workspace(&session)), morning());
        if meanwhile != Meanwhile::Waits {
            assert_eq!(open(&hq), before, "{meanwhile:?}");
            assert_eq!(hq.focus(), focus, "{meanwhile:?}");
        } else {
            assert_eq!(open(&hq), RowId::new("worktree:/work/gadgets/login"));
            let tab = Tab::Session(session.clone());
            assert_eq!(hq.view().tabs.front(), Some(&tab));
            assert_eq!(hq.focus(), Focus::Session);
        }
    }
}

/// The name of every command, with its keys and with whether these work in a text field too.
fn every_command() -> Vec<(&'static str, &'static [&'static str], bool)> {
    fn of<C, S>(
        commands: &'static [Named<C, S>],
    ) -> impl Iterator<Item = (&'static str, &'static [&'static str], bool)> {
        let commands = commands.iter();
        commands.map(|it| {
            assert_eq!(it.keys.is_empty(), it.caps.is_empty(), "{}", it.name);
            let in_a_field = it.keys.iter().any(|key| it.has(key, Focus::Text));
            (it.name, it.keys, in_a_field)
        })
    }
    of(komrade_hq_shell::COMMANDS)
        .chain(of(komrade_hq_inbox::COMMANDS))
        .chain(of(komrade_hq_change::COMMANDS))
        .collect()
}

#[test]
fn no_key_is_bound_twice_and_no_two_commands_have_one_name() {
    let commands = every_command();
    let keys: Vec<&str> = commands.iter().flat_map(|it| it.1).copied().collect();
    for (at, key) in keys.iter().enumerate() {
        assert!(!keys[at + 1..].contains(key), "`{key}` is bound twice");
        if let Some((first, _)) = key.split_once(' ') {
            assert!(!keys.contains(&first), "`{first}` does something alone");
        }
    }
    let of_the_terminal = komrade_hq_terminal::COMMANDS.iter().map(|it| it.name);
    let of_the_mail = komrade_hq_mail::COMMANDS.iter().map(|it| it.name);
    let names: Vec<&str> = commands
        .iter()
        .map(|it| it.0)
        .chain(of_the_terminal)
        .chain(of_the_mail)
        .chain(komrade_hq_journal::COMMANDS.iter().map(|it| it.name))
        .chain(komrade_hq_questions::COMMANDS.iter().map(|it| it.name))
        .chain(komrade_hq_change::STAMPS.iter().map(|it| it.name))
        .collect();
    for (at, name) in names.iter().enumerate() {
        assert!(!names[at + 1..].contains(name), "two are called `{name}`");
    }
    let in_a_field = commands.iter().filter(|it| it.2).flat_map(|it| it.1);
    for key in in_a_field {
        let mut taken = komrade_hq_inbox::FIELD_KEYS.iter();
        assert!(!taken.any(|binding| binding.key == *key), "{key}");
    }
}

/// The palette as the window shows it.
fn palette(hq: &Hq) -> &PaletteView<Command> {
    hq.view().palette.expect("the palette is open")
}

/// The titles of the lines under the caption `under`.
fn under<'a>(hq: &'a Hq, under: &str) -> Vec<&'a str> {
    let lines = palette(hq).lines.iter();
    let lines = lines.filter(|line| line.under == under);
    lines.map(|line| line.title.as_str()).collect()
}

fn typed(hq: &mut Hq, query: &str) {
    let query = query.to_owned();
    let search = Command::Palette(PaletteCommand::Search { query });
    assert_eq!(hq.handle(Input::Command(search), morning()), []);
}

#[test]
fn the_ages_in_the_palette_count_until_now_when_the_streams_said_nothing_since() {
    let mut hq = over_the_fixtures();
    let mut ages = |now| {
        let toggle = Command::Shell(ShellCommand::Open(Page::EVERYTHING));
        hq.handle(Input::Command(toggle.clone()), now);
        let lines = palette(&hq).lines.iter();
        let places = lines.filter(|line| line.under == "Workspaces");
        let ages = places.map(|line| line.right.clone());
        // One that nothing changed has none.
        let ages: Vec<String> = ages.filter(|age| !age.is_empty()).collect();
        hq.handle(Input::Command(toggle), now);
        ages
    };
    // The fixtures are from the day before.
    let evening: Timestamp = "2026-12-01T18:00:00Z".parse().unwrap();
    let before = ages(evening);
    let after = ages(evening + TimeDelta::days(1));
    assert!(!before.is_empty() && before.len() == after.len());
    for (before, after) in before.iter().zip(&after) {
        assert_ne!(before, after);
    }
}

/// The workspace that the window shows.
fn open(hq: &Hq) -> RowId {
    let open = hq.view().inbox.open.clone();
    open.expect("a workspace is open")
}

#[test]
fn the_palette_has_what_every_feature_can_do_now_and_every_place() {
    let mut hq = over_the_fixtures();
    let sessions = Input::Sessions(fixtures::sessions_at(morning()));
    hq.handle(sessions, morning());
    open_changes(&mut hq);
    press(&mut hq, "cmd-l");
    press(&mut hq, "cmd-k");
    assert_eq!(hq.focus(), Focus::Menu);

    let commands = under(&hq, "Commands");
    assert_eq!(
        commands[..15],
        [
            "Filter: Inbox",
            "New workspace",
            "Walkie Talkie",
            "Hotline",
            "Briefing",
            "Journal",
            "Refresh",
            "New session",
            "Go to a file",
            "Go to its session",
            "Open in my terminal",
            "Open Changes",
            "Display options",
            "Hide or show the files",
            "Split or unified diff",
        ],
        "what I want often comes first"
    );
    for of_each in ["Adopt a worktree", "One file or every file", "Every key"] {
        assert!(commands.contains(&of_each), "{of_each}: {commands:?}");
    }
    for moves in [
        "Search the list",
        "Next in the list",
        "Collapse or expand the file",
    ] {
        assert!(
            !commands.contains(&moves),
            "{moves} is not listed until I type"
        );
    }
    assert!(!commands.contains(&"Command palette"));
    assert!(!commands.contains(&"Copy the selection"), "there is none");
    for places in ["Workspaces", "Sessions", "Pull requests"] {
        assert!(!under(&hq, places).is_empty(), "{places}");
    }

    typed(&mut hq, "next in the list");
    assert_eq!(under(&hq, "Commands"), ["Next in the list"]);
    typed(&mut hq, "every file");
    let of_changes = ["One file or every file", "Only the new files or every one"];
    assert_eq!(under(&hq, "Commands"), of_changes);
    let effects = press(&mut hq, "enter");
    assert_eq!(effects, [Effect::Keep(hq.settings())]);
    assert_eq!(hq.settings().change.scope, DiffScope::AllFiles);
    assert_eq!(hq.view().palette, None);
    assert_eq!(hq.focus(), Focus::Commands);
}

#[test]
fn the_palette_opens_in_the_search_field_and_gives_the_keys_back_to_it() {
    let mut hq = over_the_fixtures();
    press(&mut hq, "/");
    press(&mut hq, "cmd-k");
    assert_eq!(hq.command_for("cmd-r"), None, "it has the keys");
    press(&mut hq, "cmd-k");
    assert_eq!(hq.view().palette, None);
    assert_eq!(hq.focus(), Focus::Text);
}

#[test]
fn the_palette_and_enter_go_back_to_the_workspace_before_this_one() {
    let mut hq = over_the_fixtures();
    let first = open(&hq);
    let attaches_at = hq.wakes_at().expect("its session will be attached to");
    let passed = hq.handle(Input::TimePassed, attaches_at);
    assert_eq!(passed, [], "there is no room for a terminal yet");
    let at = hq.wakes_at().expect("the workspace will count as opened");
    let kept = hq.handle(Input::TimePassed, at);
    assert!(
        matches!(kept.as_slice(), [Effect::KeepRecentlyOpened(_)]),
        "{kept:?}"
    );

    press(&mut hq, "cmd-k");
    assert_eq!(under(&hq, "Opened last"), Vec::<&str>::new(), "it is open");
    let places = palette(&hq).lines.iter();
    let mut places = places.filter(|line| line.under == "Workspaces");
    let other = places.find(|line| line.id != first.as_str());
    let id = other.expect("another workspace").id.clone();
    let choose = Command::Palette(PaletteCommand::ChooseLine { id: id.clone() });
    let effects = hq.handle(Input::Command(choose), at);
    let keeps = |it: &Effect| matches!(it, Effect::KeepRecentlyOpened(_));
    assert!(effects.iter().any(keeps), "{effects:?}");
    assert_eq!(open(&hq).as_str(), id);

    for back in [first.as_str(), id.as_str()] {
        press(&mut hq, "cmd-k");
        assert_eq!(under(&hq, "Opened last").len(), 1);
        press(&mut hq, "enter");
        assert_eq!(open(&hq).as_str(), back);
    }

    press(&mut hq, "cmd-k");
    let all = |hq: &Hq| {
        let lines = palette(hq).lines.iter();
        lines.filter(|line| line.id == first.as_str()).count()
    };
    assert_eq!(all(&hq), 1, "it is not listed twice");
}

#[test]
fn a_window_starts_with_the_workspaces_that_were_opened_before_it() {
    let known = komrade_hq_inbox::fixtures::changes()
        .into_iter()
        .find(|named| named.change.branch == "main")
        .expect("a workspace of the fixtures is on main")
        .row;
    let text = format!("workspaces = [\"it is gone\", \"{known}\"]");
    let recently = RecentlyOpened::read(&text).unwrap();
    let mut hq = that_lays_out_itself().after(recently);
    hq.handle(Input::Review(fixtures::snapshot()), morning());
    press(&mut hq, "cmd-k");
    let lines = &palette(&hq).lines;
    assert_eq!(lines[0].under, "Opened last");
    assert_eq!(lines[0].id, known.as_str());
    assert_eq!(
        lines[1].under, "Commands",
        "the one that is gone is not listed"
    );
}

#[test]
fn display_options_open_in_the_palette_which_stays_open_while_i_change_them() {
    let mut hq = over_the_fixtures();
    press(&mut hq, "cmd-k");
    typed(&mut hq, "display options");
    press(&mut hq, "enter");
    let titles: Vec<&str> = palette(&hq)
        .lines
        .iter()
        .map(|it| it.title.as_str())
        .collect();
    assert_eq!(
        titles,
        [
            "Changed in",
            "Unread counts",
            "Show",
            "Files at the side",
            "Files",
            "Open a change on",
            "Overview",
            "Code size"
        ]
    );

    for _ in 0..3 {
        press(&mut hq, "down");
    }
    let kept = press(&mut hq, "enter");
    assert_eq!(kept, [Effect::Keep(hq.settings())]);
    assert_eq!(hq.settings().change.file_tree, FileTree::Hidden);
    let shown = palette(&hq);
    assert_eq!(
        (shown.at, shown.lines[3].right.as_str()),
        (Some(3), "Hidden")
    );
    press(&mut hq, "escape");
    assert_eq!(hq.focus(), Focus::Commands);
}

#[test]
fn the_page_of_the_worktrees_closes_when_none_is_left() {
    let mut hq = over_the_fixtures();
    press(&mut hq, "u");
    assert_eq!(hq.focus(), Focus::Menu);
    let none = Input::Review(fixtures::snapshot_without_project_at(morning()));
    hq.handle(none, morning());
    assert_eq!(hq.view().palette, None);
    assert_eq!(hq.focus(), Focus::Commands);
}

#[test]
fn every_key_is_listed_by_what_it_is_about_and_only_while_that_is_open() {
    let mut hq = over_the_fixtures();
    assert_eq!(hq.view().keys, None);
    press(&mut hq, "?");
    let keys = hq.view().keys.expect("the list of every key");
    let of_the_mail = komrade_hq_mail::COMMANDS.iter().map(|it| it.keys);
    let commands = every_command().into_iter().map(|it| it.1);
    let of_the_questions = komrade_hq_questions::COMMANDS.iter().map(|it| it.keys);
    let of_the_stamps = komrade_hq_change::STAMPS.iter().map(|it| it.keys);
    let with_a_key = commands.chain(of_the_mail).chain(of_the_questions);
    let of_the_history = komrade_hq::undoing::COMMANDS.iter().map(|it| it.keys);
    let of_the_overview = komrade_hq_change::overview::COMMANDS
        .iter()
        .map(|it| it.keys);
    let of_the_journal = komrade_hq_journal::COMMANDS.iter().map(|it| it.keys);
    let with_a_key = with_a_key
        .chain(of_the_journal)
        .chain(of_the_stamps)
        .chain(of_the_history)
        .chain(of_the_overview);
    let with_a_key = with_a_key.filter(|it| !it.is_empty()).count();
    // ⌘1 to ⌘9 are no command each, and ⌘V is the one key of a terminal that the code has not. The four arrows have one
    // line together, those that move a tab and those that go to a pane.
    assert_eq!(keys.len(), with_a_key + 2 - 2 * 3);
    assert!(keys.windows(2).all(|pair| pair[0].group <= pair[1].group));
    assert_eq!(hq.command_for("j"), None, "it has the keys");
    press(&mut hq, "escape");
    assert_eq!(hq.view().keys, None);
}

/// Clicks on the row `row` of the code, in one column.
fn mark(hq: &mut Hq, row: usize) {
    let at = CodePoint {
        row,
        side: Side::Unified,
        column: 0,
    };
    let press = Press::Place;
    in_the_change(hq, ChangeCommand::Press { at, press });
    in_the_change(hq, ChangeCommand::Release);
}

#[test]
fn a_letter_is_a_stamp_while_a_line_is_marked_and_what_the_table_says_at_any_other_time() {
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    let of_the_table = |hq: &Hq| ["w", "t", "b", "u", "escape"].map(|key| hq.command_for(key));
    let before = of_the_table(&hq);
    let stamp = |kind| Some(Command::Change(ChangeCommand::Stamp { kind }));
    assert_ne!(before[0], stamp(StampKind::Why));

    mark(&mut hq, 3);
    assert_eq!(hq.command_for("w"), stamp(StampKind::Why));
    assert_eq!(hq.command_for("b"), stamp(StampKind::Bad));
    let why = stamp(StampKind::Why).map(Pressed::Runs);
    assert_eq!(Some(hq.key("w", morning())), why);
    assert_eq!(hq.held("w", morning()), Pressed::Done, "one press sets one");
    let j = hq.command_for("j");
    assert!(
        j.is_some() && j != stamp(StampKind::Keep),
        "every other key"
    );

    // A letter after G is of G, whether that makes something of it or not.
    assert_eq!(hq.key("g", morning()), Pressed::Waits);
    let of_g = hq.command_for("g b").map(Pressed::Runs);
    assert!(of_g.is_some());
    assert_eq!(Some(hq.key("b", morning())), of_g);
    assert_eq!(hq.key("g", morning()), Pressed::Waits);
    let after = hq.key("t", morning());
    assert_ne!(Some(after), stamp(StampKind::Test).map(Pressed::Runs));

    // The list has the keys, and its letters.
    press(&mut hq, "cmd-l");
    assert_ne!(hq.command_for("w"), stamp(StampKind::Why));
    open_changes(&mut hq);
    press(&mut hq, "escape");
    assert_eq!(of_the_table(&hq), before);
}

/// A push would say that the code changed and that the keys wait.
#[test]
fn a_field_on_the_code_that_i_leave_for_another_tab_a_new_shell_or_a_place_says_nothing() {
    for goes in [
        ShellCommand::Tabs(TabCommand::Next),
        ShellCommand::Tabs(TabCommand::Start(NewSession::Shell)),
        ShellCommand::Show(Screen::WalkieTalkie),
        ShellCommand::Show(Screen::Questions),
    ] {
        let mut hq = over_the_fixtures();
        has_room(&mut hq);
        open_changes(&mut hq);
        mark(&mut hq, 3);
        press(&mut hq, "c");
        assert_eq!(hq.focus(), Focus::TextInPlace);

        let effects = hq.handle(Input::Command(Command::Shell(goes.clone())), morning());
        for effect in effects {
            // A new session is in front once the daemon started it, and the list has it.
            if let Effect::StartInTabs(start) = effect {
                let started = StartAnswer::Started(another_session());
                let answer = Input::StartAnswered {
                    start,
                    answer: started,
                };
                hq.handle(answer, morning());
                hq.handle(
                    Input::Review(with_another_session(&another_session())),
                    morning(),
                );
            }
        }

        assert_eq!(hq.view().toasts.len(), 0, "{goes:?}");
        assert_ne!(hq.focus(), Focus::TextInPlace, "{goes:?}");
    }
}

/// The rest of what I write, and its `⏎`, would be a prompt or a command there.
#[test]
fn a_session_that_i_started_takes_no_keys_out_of_what_i_write() {
    let the_shell = |effects: Vec<Effect>| {
        let start = effects.into_iter().find_map(|effect| match effect {
            Effect::StartInTabs(start) => Some(start),
            _ => None,
        });
        start.expect("a shell is asked for")
    };
    let starts = ShellCommand::Tabs(TabCommand::Start(NewSession::Shell));
    let starts = Input::Command(Command::Shell(starts));
    let writes = || {
        let words = WrittenText::new("Why?");
        Input::Command(Command::Change(ChangeCommand::WordsTyped { words }))
    };
    let searches = || {
        let query = "or".to_owned();
        Input::Command(Command::Inbox(InboxCommand::Search { query }))
    };
    let comes = |hq: &mut Hq, start: SessionStart| {
        let answer = StartAnswer::Started(another_session());
        hq.handle(Input::StartAnswered { start, answer }, morning());
        let listed = with_another_session(&another_session());
        hq.handle(Input::Review(listed), morning());
    };
    let looks_up = || {
        let query = "re".to_owned();
        Input::Command(Command::Palette(PaletteCommand::Search { query }))
    };
    let at_a_line = || {
        let mut hq = over_the_fixtures();
        has_room(&mut hq);
        open_changes(&mut hq);
        mark(&mut hq, 3);
        hq
    };

    // The field opens after I asked for the shell.
    let mut hq = at_a_line();
    let start = the_shell(hq.handle(starts, morning()));
    press(&mut hq, "c");
    comes(&mut hq, start);
    assert_eq!(hq.focus(), Focus::TextInPlace);

    // It was open before, and I write on.
    for (key, types) in [("c", writes()), ("/", searches())] {
        let mut hq = at_a_line();
        if key == "/" {
            press(&mut hq, "cmd-l");
        }
        press(&mut hq, key);
        let focus = hq.focus();
        assert!(matches!(focus, Focus::Text | Focus::TextInPlace), "{key}");
        let start = the_shell(press(&mut hq, "cmd-d"));
        hq.handle(types, morning());
        comes(&mut hq, start);
        assert_eq!(hq.focus(), focus, "{key}");
    }

    // The palette is open over the search, which has the keys again after it.
    let mut hq = at_a_line();
    press(&mut hq, "cmd-l");
    press(&mut hq, "/");
    let start = the_shell(press(&mut hq, "cmd-d"));
    press(&mut hq, "cmd-k");
    hq.handle(looks_up(), morning());
    comes(&mut hq, start);
    press(&mut hq, "escape");
    assert_eq!(hq.view().palette, None);
    assert_eq!(hq.focus(), Focus::Text);
}

/// It would be selected and end a note that I write, and the rest of that would be commands of the list.
#[test]
fn a_workspace_that_i_made_is_not_selected_while_i_write() {
    let session = SessionId::from("b2c3d4e5");
    let is_made = |hq: &mut Hq| {
        let made_up = fixtures::MadeUp::default();
        let effects = press(hq, "cmd-n");
        answered(hq, effects, &made_up);
        type_a_name(hq, "login", &made_up);
        let effects = press(hq, "cmd-enter");
        let [Effect::StartWorkspace { question, .. }] = effects.as_slice() else {
            panic!("a workspace is made: {effects:?}");
        };
        let outcome = Outcome::Made {
            workspace: "gadgets/login".parse().unwrap(),
            session: Some(session.clone()),
        };
        let question = *question;
        hq.handle(Input::WorkStarted { question, outcome }, morning());
    };
    let is_listed = |hq: &mut Hq| {
        hq.handle(Input::Review(with_the_new_workspace(&session)), morning());
    };
    let at_a_note = || {
        let mut hq = over_the_fixtures();
        open_changes(&mut hq);
        mark(&mut hq, 3);
        press(&mut hq, "c");
        assert_eq!(hq.focus(), Focus::TextInPlace);
        hq
    };
    let writes = |words: &str| {
        let words = WrittenText::new(words);
        Input::Command(Command::Change(ChangeCommand::WordsTyped { words }))
    };

    // I write on in a note that was open before.
    let mut hq = at_a_note();
    let before = open(&hq);
    is_made(&mut hq);
    hq.handle(writes("Why?"), morning());
    is_listed(&mut hq);
    assert_eq!((open(&hq), hq.focus()), (before, Focus::TextInPlace));

    // The note opens after it was made.
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    let before = open(&hq);
    is_made(&mut hq);
    mark(&mut hq, 3);
    press(&mut hq, "c");
    is_listed(&mut hq);
    assert_eq!((open(&hq), hq.focus()), (before, Focus::TextInPlace));

    // I write an answer in the Briefing, and come back to the workspace that I left.
    let mut hq = over_the_fixtures();
    hq.handle(says_open(&["a"]), morning());
    let before = open(&hq);
    is_made(&mut hq);
    keys(
        &mut hq,
        &["g", "b"],
        morning(),
        &mut fixtures::MadeUp::default(),
    );
    keys(&mut hq, &["m"], morning(), &mut fixtures::MadeUp::default());
    assert_eq!(hq.focus(), Focus::TextInPlace);
    is_listed(&mut hq);
    assert_eq!((open(&hq), hq.focus()), (before, Focus::TextInPlace));
}

#[test]
fn r_and_v_are_asked_of_review_and_shown_once_it_says_so() {
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    let mut review = fixtures::MadeUp::default();
    let mut answered = |hq: &mut Hq, key: &str| {
        let [effect @ Effect::MarkChange(_)] = &press(hq, key)[..] else {
            panic!("{key} asks review for a mark");
        };
        let before = hq.view().side.marks.clone();
        for input in review.answers(effect.clone(), morning()) {
            hq.handle(input, morning());
        }
        let marks = |marks: &Option<MarksView>| marks.clone().expect("files that changed");
        (marks(&before), marks(&hq.view().side.marks))
    };

    let (before, after) = answered(&mut hq, "v");
    assert_eq!(after.viewed, before.viewed + 1);
    let (before, after) = answered(&mut hq, "v");
    assert_eq!(after.viewed, before.viewed - 1);

    let (before, after) = answered(&mut hq, "r");
    assert!(before.new.is_some(), "the fixtures have new files");
    assert_eq!((after.new, after.note), (None, Some(MarksNote::NothingNew)));
    assert_eq!(hq.view().toasts.len(), 0);

    let not_there = NotMarked::NotAnswered {
        reason: "no daemon answers".to_owned(),
    };
    hq.handle(Input::Marked(Err(not_there)), morning());
    assert_eq!(hq.view().toasts.len(), 1);
}

#[test]
fn the_history_takes_back_what_i_marked_and_what_i_wrote_in_turn_and_sets_it_again() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    let stands = |hq: &Hq| {
        let marks = hq.view().side.marks.clone().expect("files that changed");
        (marks.viewed, marks.new, hq.view().stamps.not_sent)
    };
    let mut stood = vec![stands(&hq)];
    keys(&mut hq, &["v"], morning(), made_up);
    stood.push(stands(&hq));
    mark(&mut hq, 3);
    keys(&mut hq, &["w"], morning(), made_up);
    stood.push(stands(&hq));
    keys(&mut hq, &["escape", "r"], morning(), made_up);
    stood.push(stands(&hq));
    assert!(stood.windows(2).all(|it| it[0] != it[1]), "{stood:?}");

    for stood in stood.iter().rev().skip(1) {
        keys(&mut hq, &["cmd-z"], morning(), made_up);
        assert_eq!(stands(&hq), *stood);
    }
    assert_eq!(hq.command_for("cmd-z"), None);
    for stood in &stood[1..] {
        keys(&mut hq, &["cmd-shift-z"], morning(), made_up);
        assert_eq!(stands(&hq), *stood);
    }
    assert_eq!(hq.command_for("cmd-shift-z"), None);
    assert_eq!(hq.view().toasts.len(), 0);
}

#[test]
fn r_and_then_undo_brings_back_what_was_new_and_the_dot_of_the_card() {
    let first = fixtures::snapshot();
    let made_up = &mut fixtures::MadeUp {
        inbox: komrade_hq_inbox::fixtures::InboxOfAStream::of(&first),
        ..Default::default()
    };
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    let stands = |hq: &Hq| {
        let view = hq.view();
        let new = view.side.marks.as_ref().map(|it| it.new);
        let tiles = view.inbox.groups.iter().flat_map(|it| it.tiles());
        let selected = tiles.into_iter().find(|it| it.selected);
        (new, selected.expect("the workspace I am in").dot)
    };
    let before = stands(&hq);
    assert!(before.1.is_some());

    // One key right after the other, and review answers both later.
    let asked = press(&mut hq, "r");
    assert_eq!(press(&mut hq, "cmd-z"), []);
    for effect in asked {
        for answer in made_up.answers(effect, morning()) {
            does(&mut hq, answer, made_up);
        }
    }
    assert_eq!(stands(&hq), before);
    assert_eq!(hq.command_for("cmd-z"), None, "it was one step");

    keys(&mut hq, &["cmd-shift-z"], morning(), made_up);
    assert_eq!(stands(&hq), (Some(None), None), "nothing is new or unread");
    keys(&mut hq, &["cmd-z"], morning(), made_up);
    assert_eq!(stands(&hq), before);
    assert_eq!(hq.view().toasts.len(), 0);
}

#[test]
fn v_and_then_undo_at_once_takes_back_the_v() {
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    let made_up = &mut fixtures::MadeUp::default();
    let viewed = |hq: &Hq| hq.view().side.marks.as_ref().map(|it| it.viewed);
    let before = viewed(&hq);
    let asked = press(&mut hq, "v");
    assert_eq!(press(&mut hq, "cmd-z"), [], "it waits for the answer");
    let [Effect::MarkChange(_)] = &asked[..] else {
        panic!("review is asked for a mark, and not {asked:?}");
    };
    for effect in asked {
        for answer in made_up.answers(effect, morning()) {
            does(&mut hq, answer, made_up);
        }
    }
    assert_eq!(viewed(&hq), before);
    assert_eq!(hq.command_for("cmd-z"), None);
    assert!(hq.command_for("cmd-shift-z").is_some());
}

#[test]
fn the_steps_about_a_change_go_when_it_leaves_the_inbox() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    keys(&mut hq, &["v"], morning(), made_up);
    assert!(hq.command_for("cmd-z").is_some());
    let StreamMessage::Snapshot(mut empty) = fixtures::snapshot() else {
        panic!("it starts with a snapshot");
    };
    empty.state.groups.clear();
    hq.handle(Input::Review(StreamMessage::Resync(empty)), morning());
    assert!(hq.command_for("cmd-z").is_some(), "it may be on its way");
    hq.handle(
        Input::TimePassed,
        morning() + chrono::TimeDelta::seconds(10),
    );
    assert_eq!(hq.command_for("cmd-z"), None);
}

#[test]
fn words_of_mine_on_a_change_that_left_are_handed_to_me_when_i_undo_what_i_did_with_them() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    mark(&mut hq, 3);
    keys(&mut hq, &["c"], morning(), made_up);
    let words = WrittenText::new("Is this right?");
    let typed = ChangeCommand::WordsTyped { words };
    does(&mut hq, Input::Command(Command::Change(typed)), made_up);
    keys(&mut hq, &["enter"], morning(), made_up);
    let StreamMessage::Snapshot(mut empty) = fixtures::snapshot() else {
        panic!("it starts with a snapshot");
    };
    empty.state.groups.clear();
    hq.handle(Input::Review(StreamMessage::Resync(empty)), morning());
    hq.handle(
        Input::TimePassed,
        morning() + chrono::TimeDelta::seconds(10),
    );

    let asked = press(&mut hq, "cmd-z");
    let [Effect::Draft(Write::Delete(gone))] = &asked[..] else {
        panic!("review is asked, and not {asked:?}");
    };
    let refused = NotWritten::Refused(DraftError::UnknownChange {
        repository: gone.repository.clone(),
        branch: gone.branch.clone(),
    });
    hq.handle(Input::Drafted(Err(refused)), morning());

    let toasts = hq.view().toasts;
    let [toast] = toasts else {
        panic!("one toast, and not {toasts:?}");
    };
    assert_eq!(toast.toast.title, "It was not taken back");
    let Some(ToastButton::Copies(button)) = &toast.toast.button else {
        panic!("it has my words");
    };
    assert_eq!(button.copies, "Is this right?");
    assert_eq!(hq.command_for("cmd-z"), None);
}

#[test]
fn the_made_up_review_refuses_to_put_a_stamp_back_in_both_ways() {
    use komrade_hq_change::fixtures::{Desk, RestoringScene};
    for (scene, has_copy) in [
        (RestoringScene::NoFiles, false),
        (RestoringScene::Refused, true),
    ] {
        let made_up = &mut fixtures::MadeUp {
            desk: Desk::that_restores(scene),
            ..Default::default()
        };
        let mut hq = over_the_fixtures();
        open_changes(&mut hq);
        let point = |column| CodePoint {
            row: 12,
            side: Side::Unified,
            column,
        };
        let press = Press::Place;
        let style = DiffStyle::Unified;
        for command in [
            ChangeCommand::LayOut { style },
            ChangeCommand::Press {
                at: point(11),
                press,
            },
            ChangeCommand::Drag { to: point(19) },
            ChangeCommand::Release,
        ] {
            does(&mut hq, Input::Command(Command::Change(command)), made_up);
        }
        keys(&mut hq, &["u", "cmd-z"], morning(), made_up);

        let [toast] = hq.view().toasts else {
            panic!("one toast says it");
        };
        assert_eq!(toast.toast.title, "It was not taken back");
        assert_eq!(toast.toast.button.is_some(), has_copy);
        assert_eq!(hq.command_for("cmd-z").is_some(), !has_copy);
    }
}

#[test]
fn a_marked_line_takes_r_for_its_stamp_and_leaves_v_to_the_file() {
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    let in_changes = |command| Some(Command::Change(command));
    assert_eq!(hq.command_for("r"), in_changes(ChangeCommand::MarkSeen));

    mark(&mut hq, 3);

    let kind = StampKind::Rename;
    assert_eq!(
        hq.command_for("r"),
        in_changes(ChangeCommand::Stamp { kind })
    );
    assert_eq!(hq.command_for("v"), in_changes(ChangeCommand::ToggleViewed));
}

#[test]
fn a_stamp_is_asked_of_review_and_my_words_have_the_keys_until_i_keep_them() {
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    mark(&mut hq, 3);
    let effects = press(&mut hq, "r");
    let [Effect::Draft(Write::Add(add))] = &effects[..] else {
        panic!("review is asked for a comment, and not {effects:?}");
    };
    assert_eq!(add.says.stamp, Some(StampKind::Rename));
    let not_there = NotWritten::NotAnswered {
        reason: "no daemon answers".to_owned(),
    };
    hq.handle(Input::Drafted(Err(not_there)), morning());
    assert_eq!(hq.view().toasts.len(), 1);

    assert_eq!(press(&mut hq, "c"), []);
    assert_eq!(hq.focus(), Focus::TextInPlace);
    for letter in ["r", "g", "j", "backspace"] {
        assert_eq!(hq.command_for(letter), None, "{letter} is text");
    }
    press(&mut hq, "cmd-k");
    assert_eq!(hq.focus(), Focus::Menu);
    press(&mut hq, "escape");
    assert_eq!(hq.focus(), Focus::TextInPlace, "back where I was");
    press(&mut hq, "escape");
    assert_eq!(hq.focus(), Focus::Tab);
    let mark = Some(Command::Change(ChangeCommand::EndSelection));
    assert_eq!(hq.command_for("escape"), mark, "the mark is still there");
}

#[test]
fn g_and_then_i_filters_the_list_when_they_follow_each_other_closely() {
    let filter = Pressed::Runs(Command::Inbox(InboxCommand::ToggleInbox));
    let mut hq = over_the_fixtures();
    assert_eq!(hq.key("i", morning()), Pressed::Nothing);
    assert_eq!(hq.key("g", morning()), Pressed::Waits);
    assert_eq!(hq.key("i", morning() + NEXT_KEY_WITHIN), filter);
    assert_eq!(hq.key("i", morning()), Pressed::Nothing, "G is used up");

    assert_eq!(hq.key("g", morning()), Pressed::Waits);
    let next = Pressed::Runs(Command::Inbox(InboxCommand::NextRow));
    assert_eq!(hq.key("j", morning()), next, "a key that G does not begin");

    assert_eq!(hq.key("g", morning()), Pressed::Waits);
    assert_eq!(hq.key("i", noon()), Pressed::Nothing, "it is long ago");

    press(&mut hq, "/");
    assert_eq!(hq.key("g", morning()), Pressed::Nothing, "it is text");
}

#[test]
fn a_key_that_i_hold_runs_its_command_again_only_when_that_goes_one_further() {
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    press(&mut hq, "cmd-l");
    for key in ["j", "up", "cmd-]", "cmd-["] {
        let pressed = hq.key(key, morning());
        assert!(matches!(pressed, Pressed::Runs(_)), "{key}");
        assert_eq!(hq.held(key, morning()), pressed);
    }
    for key in ["space", "x", "\\", "cmd-r", "alt-a", "cmd-+", "?", "cmd-k"] {
        assert!(matches!(hq.key(key, morning()), Pressed::Runs(_)), "{key}");
        assert_eq!(hq.held(key, morning()), Pressed::Done, "{key}");
    }
    assert_eq!(hq.key("g", morning()), Pressed::Waits);
    assert_eq!(hq.held("g", morning()), Pressed::Done);

    // What the key brought up does not get it: a field would have it as text.
    press_and_hold(&mut hq, "/");
    assert_eq!(hq.focus(), Focus::Text);
    assert_eq!(hq.held("/", morning()), Pressed::Done);
    assert_eq!(hq.key("a", morning()), Pressed::Nothing, "it is text");
    assert_eq!(hq.held("a", morning()), Pressed::Nothing, "and more of it");

    press_and_hold(&mut hq, "cmd-k");
    let at = |hq: &Hq| hq.view().palette.map(|palette| palette.at);
    assert_eq!(at(&hq), Some(Some(0)));
    let down = hq.key("down", morning());
    assert_eq!(hq.held("down", morning()), down);
    assert!(matches!(hq.key("enter", morning()), Pressed::Runs(_)));
    assert_eq!(hq.held("enter", morning()), Pressed::Done);
    press_and_hold(&mut hq, "escape");
    assert_eq!(at(&hq), None);
    assert!(hq.view().inbox.search.is_some(), "it is behind the palette");
}

/// Presses `key` as the window does, and holds it down until it came once more.
fn press_and_hold(hq: &mut Hq, key: &str) {
    let pressed = hq.key(key, morning());
    run(hq, pressed);
    let held = hq.held(key, morning());
    run(hq, held);
}

fn run(hq: &mut Hq, pressed: Pressed) {
    if let Pressed::Runs(command) = pressed {
        hq.handle(Input::Command(command), morning());
    }
}

#[test]
fn the_list_can_be_hidden_and_still_be_gone_through() {
    let mut hq = over_the_fixtures();
    let before = open(&hq);
    press(&mut hq, "\\");
    assert_eq!(hq.view().list, Panel::Hidden);
    hq.handle(
        Input::Command(Command::Inbox(InboxCommand::NextWorkspace)),
        morning(),
    );
    let at = |hq: &Hq| {
        let mut tiles = hq.view().inbox.groups.iter().flat_map(|it| it.tiles());
        tiles.find(|tile| tile.selected).map(|tile| tile.id.clone())
    };
    assert_ne!(at(&hq), Some(before));
    press(&mut hq, "/");
    assert_eq!(hq.view().list, Panel::Shown);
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
fn an_unread_change_is_marked_read_once_at_the_head_that_counts_when_i_open_its_changes() {
    const PUSHED: &str = "1111111111111111111111111111111111111111";
    const LOCAL: &str = "2222222222222222222222222222222222222222";
    let mut hq = that_lays_out_itself();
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
    let selected = hq.handle(select(), morning());
    let opened = open_changes(&mut hq);
    let again = hq.handle(select(), morning());
    let said_again = hq.handle(
        Input::Change {
            change: change.clone(),
            message: unread_at(PUSHED, LOCAL),
        },
        noon(),
    );

    assert_eq!(shown, [], "the selection came to it by itself");
    let reads = |effect: &Effect| matches!(effect, Effect::MarkRead { .. });
    assert!(!selected.iter().any(reads), "its session is in front");
    let opened: Vec<Effect> = opened.into_iter().filter(reads).collect();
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
fn an_unread_change_behind_another_window_is_marked_read_once_the_window_is_back() {
    const PUSHED: &str = "1111111111111111111111111111111111111111";
    let mut hq = over_the_fixtures();
    let selected = hq.view().streams.first().map(|(change, _)| change.clone());
    let change = selected.expect("the selected row names a change");
    let message = unread_at(PUSHED, PUSHED);
    hq.handle(
        Input::Change {
            change: change.clone(),
            message,
        },
        morning(),
    );
    let reads = |effects: Vec<Effect>| -> Vec<Effect> {
        let read = |effect: &Effect| matches!(effect, Effect::MarkRead { .. });
        effects.into_iter().filter(read).collect()
    };

    hq.handle(Input::WindowLeft, morning());
    let behind = open_changes(&mut hq);
    let back = hq.handle(Input::WindowActivated, morning());

    assert_eq!(reads(behind), []);
    let head = PUSHED.to_owned();
    assert_eq!(reads(back), [Effect::MarkRead { change, head }]);
}

#[test]
fn a_change_beside_a_session_is_read_each_time_i_go_to_it_and_not_as_i_work_in_the_session() {
    const FIRST: &str = "1111111111111111111111111111111111111111";
    const SECOND: &str = "2222222222222222222222222222222222222222";
    let mut hq = over_the_fixtures();
    let selected = hq.view().streams.first().map(|(change, _)| change.clone());
    let change = selected.expect("the selected row names a change");
    let pushed = |commit: &str| Input::Change {
        change: change.clone(),
        message: unread_at(commit, commit),
    };
    let reads = |effects: Vec<Effect>| -> Vec<String> {
        let read = effects.into_iter().filter_map(|effect| match effect {
            Effect::MarkRead { head, .. } => Some(head),
            _ => None,
        });
        read.collect()
    };
    hq.handle(pushed(FIRST), morning());
    assert_eq!(reads(open_changes(&mut hq)), [FIRST]);
    assert_eq!(reads(press(&mut hq, "cmd-shift-right")), [""; 0]);

    let goes = press(&mut hq, "alt-cmd-left");
    assert_eq!(hq.focus(), Focus::Session);
    assert_eq!(reads(goes), [""; 0]);
    let comes = hq.handle(pushed(SECOND), noon());
    assert_eq!(reads(comes), [""; 0], "I may not look there");
    assert_eq!(reads(press(&mut hq, "cmd-l")), [""; 0]);
    assert_eq!(reads(press(&mut hq, "alt-cmd-right")), [SECOND]);
    assert_eq!(hq.focus(), Focus::Tab);
}

#[test]
fn the_code_beside_a_session_has_its_keys_and_the_session_the_ones_that_both_have() {
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    press(&mut hq, "cmd-shift-right");
    press(&mut hq, "alt-cmd-left");
    press(&mut hq, "cmd-l");
    let every_file = hq.command_for("alt-a");
    assert!(
        matches!(every_file, Some(Command::Change(_))),
        "{every_file:?}"
    );
    let larger = Some(Command::Terminal(TerminalCommand::ZoomIn));
    assert_eq!(hq.command_for("cmd-="), larger);
    press(&mut hq, "alt-cmd-right");
    let larger = hq.command_for("cmd-=");
    assert!(matches!(larger, Some(Command::Change(_))), "{larger:?}");
}

#[test]
fn two_sessions_beside_each_other_are_both_attached_and_what_i_type_goes_to_the_one_i_go_to() {
    let another = another_session();
    let mut hq = that_lays_out_itself();
    hq.handle(Input::Review(with_another_session(&another)), morning());
    has_room(&mut hq);
    let first = attached(&mut hq, &first_session());
    hq.handle(says(first, StreamSaid::Opened), morning());

    press(&mut hq, "cmd-shift-right");
    let second = attached(&mut hq, &another);
    hq.handle(says(second, StreamSaid::Opened), morning());
    let writes = |attach| says(attach, StreamSaid::Bytes(b"$ ".to_vec()));
    assert!(hq.is_in_sight(&writes(first)) && hq.is_in_sight(&writes(second)));
    press(&mut hq, "t");
    assert_eq!(typed_to(&mut hq, "a"), Some(first));
    press(&mut hq, "alt-cmd-left");
    assert_eq!(typed_to(&mut hq, "b"), Some(second));

    // Both fit their panes until the window is behind.
    let behind = hq.handle(Input::WindowLeft, morning());
    let gives_way = |effect: &&Effect| {
        matches!(
            effect,
            Effect::Resize {
                weight: SizeWeight::GivesWay,
                ..
            }
        )
    };
    assert_eq!(behind.iter().filter(gives_way).count(), 2);
}

/// The setting counts what is here from now on, and `said` waited since before.
fn counts_here_while_it_waits(hq: &mut Hq, said: Input) -> Vec<Effect> {
    let counts = UnreadCounts::Here;
    let command = InboxCommand::CountUnread { counts };
    hq.handle(Input::Command(Command::Inbox(command)), noon());
    let unread = UnreadCounts::Pushed;
    let said = Box::new(said);
    hq.handle(Input::With { unread, said }, noon())
}

fn with_what_is_here(said: Input) -> Input {
    Input::With {
        unread: UnreadCounts::Here,
        said: Box::new(said),
    }
}

#[test]
fn what_the_inbox_said_about_the_head_from_before_is_no_answer_for_the_one_that_counts_now() {
    let before = [
        Input::Review(fixtures::snapshot()),
        Input::StreamRefused(Refusal::Unreachable),
        Input::StreamEnded,
    ];
    for said in before {
        let mut hq = that_lays_out_itself();
        hq.handle(Input::Review(fixtures::snapshot()), morning());
        let effects = counts_here_while_it_waits(&mut hq, said);
        assert_eq!(effects, [], "it is followed already");
        assert_eq!(hq.view().connection, Connection::Connecting);

        hq.handle(
            with_what_is_here(Input::Review(fixtures::snapshot())),
            noon(),
        );
        assert_eq!(hq.view().connection, Connection::Live);
    }
}

#[test]
fn what_a_change_said_about_the_head_from_before_reads_nothing_and_stands_for_nothing() {
    let said = komrade_hq_change::fixtures::changes().remove(0);
    let change = said.change.clone();
    let content = || Input::Change {
        change: change.clone(),
        message: Box::new(said.message.clone()),
    };
    let before = [
        content(),
        Input::ChangeRefused {
            change: change.clone(),
            refusal: Refusal::NotKnown,
        },
        Input::ChangeEnded {
            change: change.clone(),
        },
    ];
    for said in before {
        let mut hq = that_lays_out_itself();
        hq.handle(Input::Review(fixtures::snapshot()), morning());
        let row = komrade_hq_inbox::fixtures::changes()
            .into_iter()
            .find(|named| named.change == change)
            .expect("a row of the fixtures names the change")
            .row;
        in_the_inbox(&mut hq, InboxCommand::SelectRow { row });

        let effects = counts_here_while_it_waits(&mut hq, said);
        assert_eq!(but_for_the_files(effects), []);
        assert_eq!(stream(&hq), Some(Connection::Connecting));
        assert!(!matches!(hq.view().change, ChangeView::Files(_)));

        hq.handle(with_what_is_here(content()), noon());
        assert_eq!(stream(&hq), Some(Connection::Live));
    }
}

#[test]
fn counting_what_is_here_follows_both_streams_again_with_it_and_keeps_the_setting() {
    let mut hq = that_lays_out_itself();
    hq.handle(Input::Review(fixtures::snapshot()), morning());
    assert!(hq.view().inbox.open.is_some(), "a row is selected");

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
            Effect::LookAt { changes, unread: UnreadCounts::Here },
            Effect::Keep(kept),
        ] if changes.len() == 1 && kept.display == DisplayOptions { unread_counts: here, ..DisplayOptions::default() }
    ));
    let settings = komrade_hq::settings::Settings {
        display: DisplayOptions {
            unread_counts: here,
            ..DisplayOptions::default()
        },
        change: ChangeOptions::default(),
        ..Default::default()
    };
    let started = Hq::with_settings(settings.clone());
    assert_eq!(started.view().inbox.display, settings.display);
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
    let hidden = but_for_the_files(hidden);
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
    assert!(files.code.all_files().is_some());
}

#[test]
fn a_worktree_that_i_choose_is_adopted_and_selecting_it_then_reads_nothing() {
    let mut hq = that_lays_out_itself();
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
fn a_repository_that_i_choose_is_added_by_the_workspaces_and_a_refusal_is_shown() {
    let workspace: WorkspaceAddress = "platform/login".parse().unwrap();
    let repository: Repository = "example.com/acme/docs".parse().unwrap();
    let mut hq = that_lays_out_itself();
    let mut snapshot = komrade_hq::hq::fixtures::snapshot();
    let StreamMessage::Snapshot(holds) = &mut snapshot else {
        panic!("the fixtures begin with a snapshot");
    };
    let row = &mut holds.state.groups[0].rows[0];
    row.adoption = None;
    row.full_title = Some(workspace.to_string());
    row.can_join = vec![repository.clone()];
    hq.handle(Input::Review(snapshot), morning());
    let add = InboxCommand::AddRepository {
        workspace: workspace.clone(),
        repository: repository.clone(),
    };

    let asked = hq.handle(Input::Command(Command::Inbox(add)), morning());
    let answer = Input::Addition {
        workspace: workspace.clone(),
        repository: repository.clone(),
        outcome: AdditionOutcome::Refused {
            reason: "the disk is full".to_owned(),
        },
    };
    hq.handle(answer, morning());

    let add = Effect::AddRepository {
        workspace,
        repository,
    };
    assert_eq!(asked, [add]);
    let view = hq.view();
    let reasons: Vec<&str> = view
        .toasts
        .iter()
        .map(|it| it.toast.reason.as_str())
        .collect();
    assert_eq!(reasons, ["the disk is full"]);
}

#[test]
fn a_workspace_of_two_repositories_marks_the_one_read_that_it_is_at_and_the_other_when_i_go_there()
{
    const HEAD: &str = "1111111111111111111111111111111111111111";
    let mut hq = that_lays_out_itself();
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
    let select = || Command::Inbox(InboxCommand::SelectRow { row: row.clone() });
    hq.handle(Input::Command(select()), now);
    for change in &changes {
        let message = unread_at(HEAD, HEAD);
        let change = change.clone();
        let said = hq.handle(Input::Change { change, message }, now);
        let is_read = |effect: &Effect| matches!(effect, Effect::MarkRead { .. });
        assert!(!said.iter().any(is_read), "no tab is open: {said:?}");
    }

    let mut read_by = |command: Command| -> Vec<ChangeRef> {
        let effects = hq.handle(Input::Command(command), now);
        let read = effects.into_iter().filter_map(|effect| match effect {
            Effect::MarkRead { change, .. } => Some(change),
            _ => None,
        });
        read.collect()
    };
    let changes_tab = TabCommand::GoTo(Tab::Changes);
    let first = read_by(Command::Shell(ShellCommand::Tabs(changes_tab)));
    let again = read_by(select());
    let second = read_by(Command::Inbox(InboxCommand::NextRepository));

    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(again, []);
    assert_eq!(second.len(), 1, "{second:?}");
    assert_ne!(first, second);
    assert!(changes.contains(&first[0]) && changes.contains(&second[0]));
}

#[test]
fn coming_to_the_other_repository_in_the_code_takes_the_list_there_and_the_streams_stay_open() {
    let mut hq = over_the_fixtures();
    let view = hq.view().inbox.clone();
    let mut tiles = view.groups.iter().flat_map(|group| group.tiles());
    let workspace = tiles
        .find(|tile| tile.lines.len() == 2)
        .expect("a workspace of two repositories");
    let (first, second) = (workspace.lines[0].id.clone(), workspace.lines[1].id.clone());
    let looked = in_the_inbox(&mut hq, InboxCommand::SelectRow { row: first.clone() });
    assert_eq!(looked.map(|changes| changes.len()), Some(2));
    let opened = |hq: &Hq| {
        let view = hq.view();
        let tiles = view.inbox.groups.iter().flat_map(|group| group.tiles());
        let mut lines = tiles.flat_map(|tile| &tile.lines);
        lines.find(|line| line.opened).map(|line| line.id.clone())
    };
    assert_eq!(opened(&hq), Some(first));

    let path = last_file(&hq);
    let effects = hq.handle(
        Input::Command(Command::Change(ChangeCommand::SelectFile { path })),
        morning(),
    );

    assert_eq!(opened(&hq), Some(second));
    let follows = |effect: &Effect| matches!(effect, Effect::LookAt { .. });
    assert!(!effects.iter().any(follows), "{effects:?}");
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
    but_for_the_files(hq.handle(Input::Command(command), morning()))
}

#[test]
fn escape_closes_what_is_open_and_the_search_before_it_dismisses_a_toast() {
    let (mut hq, _) = with_a_refusal();
    assert_eq!(hq.focus(), Focus::Commands, "a toast takes no keys");

    press(&mut hq, "u");
    press(&mut hq, "escape");
    assert_eq!(hq.view().palette, None);
    assert_eq!(hq.view().toasts.len(), 1);

    press(&mut hq, "?");
    press(&mut hq, "escape");
    assert_eq!(hq.view().keys, None);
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
        command: ToastCommand::Press,
    });
    let Some(ToastButton::Copies(CopyButton { copies: text, .. })) = shown.toast.button else {
        panic!("it copies the command");
    };
    assert_eq!(
        hq.handle(Input::Command(copy), morning()),
        [Effect::Copy { text }]
    );

    let again = InboxCommand::ChooseWorktree { row: row.clone() };
    hq.handle(Input::Command(Command::Inbox(again)), morning());
    assert_eq!(hq.view().toasts, [], "it is tried again");
    refuse(&mut hq, &row);
    assert_eq!(hq.view().toasts.len(), 1);
}

/// The fixtures, with the row `id` as `row_now` makes it, or without it.
fn with_the_row(id: &RowId, row_now: impl Fn(Row) -> Option<Row>) -> Input {
    let StreamMessage::Snapshot(mut snapshot) = fixtures::snapshot() else {
        panic!("the fixtures are a snapshot");
    };
    let mut found = 0;
    for group in &mut snapshot.state.groups {
        let rows = std::mem::take(&mut group.rows).into_iter();
        let now = rows.filter_map(|row| match row.id == id.as_str() {
            true => {
                found += 1;
                row_now(row)
            }
            false => Some(row),
        });
        group.rows = now.collect();
    }
    assert_eq!(found, 1, "the fixtures have the row");
    Input::Review(StreamMessage::Snapshot(snapshot))
}

#[test]
fn show_it_goes_to_the_change_in_whatever_row_and_to_no_other_workspace_when_it_has_none() {
    use komrade_hq_change::fixtures::{Desk, SendingScene};

    let made_up = fixtures::MadeUp {
        desk: Desk::that_sends(SendingScene::NotRead),
        ..Default::default()
    };
    let not_sent = || {
        let mut hq = over_the_fixtures();
        let sessions = Input::Sessions(fixtures::sessions_at(morning()));
        hq.handle(sessions, morning());
        open_changes(&mut hq);
        let send = Command::Change(ChangeCommand::Send);
        let effects = hq.handle(Input::Command(send), morning());
        answered(&mut hq, effects, &made_up);
        assert_eq!(hq.view().toasts.len(), 1, "the file cannot be read");
        let row = open(&hq);
        (hq, row)
    };
    let show_it = |hq: &mut Hq, now: Timestamp| {
        let press = ShellCommand::Toast {
            id: hq.view().toasts[0].id,
            command: ToastCommand::Press,
        };
        hq.handle(Input::Command(Command::Shell(press)), now)
    };
    let later = morning() + TimeDelta::seconds(5);

    let selected = |hq: &Hq| {
        let mut tiles = hq.view().inbox.groups.iter().flat_map(|it| it.tiles());
        tiles.find(|it| it.selected).map(|it| it.id.clone())
    };
    let another = RowId::new("worktree:/work/acme/gadgets/keep-selection");
    let go_to_another = |hq: &mut Hq| {
        let row = another.clone();
        let select = Command::Inbox(InboxCommand::SelectRow { row });
        hq.handle(Input::Command(select), later);
        assert_eq!(open(hq), another);
    };

    // Its workspace went, and its pull request is listed still.
    let (mut hq, row) = not_sent();
    let moved = RowId::new("change:moved");
    let listed = with_the_row(&row, |row| {
        let id = moved.as_str().to_owned();
        Some(Row { id, ..row })
    });
    hq.handle(listed, morning());
    hq.handle(Input::TimePassed, later);
    go_to_another(&mut hq);
    show_it(&mut hq, later);
    assert_eq!(selected(&hq), Some(moved));
    assert_eq!(hq.view().tabs.front(), Some(&Tab::Changes));
    assert!(hq.view().stamps.list.is_some(), "the list is open");

    // Nothing is listed of it.
    let (mut hq, row) = not_sent();
    hq.handle(with_the_row(&row, |_| None), morning());
    hq.handle(Input::TimePassed, later);
    go_to_another(&mut hq);
    let before = hq.view().tabs.front().cloned();
    assert_ne!(before, Some(Tab::Changes));
    let effects = show_it(&mut hq, later);
    let reads = |it: &Effect| matches!(it, Effect::MarkRead { .. });
    assert!(!effects.iter().any(reads), "{effects:?}");
    assert_eq!(open(&hq), another);
    assert_eq!(hq.view().tabs.front(), before.as_ref());
    let [toast] = hq.view().toasts else {
        panic!("I am told");
    };
    assert!(toast.toast.title.ends_with("is not in the list"));

    // An overview that I had open stays, and the list does not open once the change is listed again.
    let (mut hq, row) = not_sent();
    hq.handle(with_the_row(&row, |_| None), morning());
    hq.handle(Input::TimePassed, later);
    go_to_another(&mut hq);
    open_changes(&mut hq);
    let overview = Command::Change(ChangeCommand::ToggleOverview);
    hq.handle(Input::Command(overview), later);
    assert!(hq.view().overview.is_some());
    show_it(&mut hq, later);
    assert!(hq.view().overview.is_some(), "it is open still");
    hq.handle(with_the_row(&row, Some), later);
    let select = Command::Inbox(InboxCommand::SelectRow { row: row.clone() });
    hq.handle(Input::Command(select), later);
    open_changes(&mut hq);
    assert_eq!(open(&hq), row);
    assert!(hq.view().stamps.list.is_none(), "it opens by itself");
}

/// Hands `hq` the answers of the fixtures to `effects`, and to what it asks for because of them. Returns what none is
/// an answer to.
fn answered(hq: &mut Hq, effects: Vec<Effect>, made_up: &fixtures::MadeUp) -> Vec<Effect> {
    let mut made_up = made_up.clone();
    let mut left = Vec::new();
    let mut effects = effects;
    while let Some(effect) = effects.pop() {
        match made_up.answers(effect.clone(), morning()).pop() {
            Some(input) => effects.extend(hq.handle(input, morning())),
            None => left.push(effect),
        }
    }
    left
}

/// The dialog of `hq`, which can be filled in.
fn dialog(hq: &Hq) -> komrade_hq_start::FormView {
    match hq.view().start {
        Some(StartView::Form(form)) => form.as_ref().clone(),
        other => panic!("the dialog can be filled in, and is not {other:?}"),
    }
}

fn type_a_name(hq: &mut Hq, name: &str, made_up: &fixtures::MadeUp) {
    let typed = Command::Start(StartCommand::Type {
        field: Field::StartFrom,
        text: name.to_owned(),
    });
    let effects = hq.handle(Input::Command(typed), morning());
    assert_eq!(answered(hq, effects, made_up), []);
}

#[test]
fn n_opens_the_dialog_at_my_place_and_it_has_every_key_until_it_closes() {
    let made_up = fixtures::MadeUp::default();
    let mut hq = over_the_fixtures();
    let effects = press(&mut hq, "n");
    assert_eq!(answered(&mut hq, effects, &made_up), []);
    assert_eq!(dialog(&hq).project, "gadgets");
    assert_eq!(hq.focus(), Focus::Menu);
    for key in ["j", "cmd-k", "cmd-r", "?"] {
        assert_eq!(hq.command_for(key), None, "{key}");
    }
    press(&mut hq, "escape");
    assert_eq!(hq.view().start, None);
    assert_eq!(hq.focus(), Focus::Commands);
}

#[test]
fn what_the_daemon_did_not_answer_the_dialog_is_asked_again_when_a_stream_says_something() {
    let made_up = fixtures::MadeUp::default();
    let mut hq = over_the_fixtures();
    let effects = press(&mut hq, "n");
    answered(&mut hq, effects, &made_up);
    let typed = Command::Start(StartCommand::Type {
        field: Field::StartFrom,
        text: "login".to_owned(),
    });
    let asked = hq.handle(Input::Command(typed), morning());
    let [Effect::AskProposals { question, .. }] = asked.as_slice() else {
        panic!("one proposal is asked for: {asked:?}");
    };
    let reason = "no daemon answers".to_owned();
    let failed = Input::Proposals {
        question: *question,
        answer: Err(NoAnswer::NotNow { reason }),
    };
    assert_eq!(hq.handle(failed, morning()), []);

    let heard = hq.handle(Input::Review(fixtures::snapshot()), morning());
    assert!(
        heard
            .iter()
            .any(|it| matches!(it, Effect::AskProposals { .. })),
        "{heard:?}"
    );
    answered(&mut hq, heard, &made_up);
    assert!(dialog(&hq).makes.is_some());
}

#[test]
fn a_session_that_did_not_start_is_said_in_the_dialog_and_the_workspace_is_asked_for_once() {
    let made_up = fixtures::MadeUp {
        creating: fixtures::Creating::SessionNotStarted,
        ..fixtures::MadeUp::default()
    };
    let mut hq = over_the_fixtures();
    let effects = press(&mut hq, "n");
    answered(&mut hq, effects, &made_up);
    type_a_name(&mut hq, "login", &made_up);
    let effects = press(&mut hq, "cmd-enter");
    assert!(matches!(
        effects.as_slice(),
        [Effect::StartWorkspace { .. }]
    ));
    assert_eq!(answered(&mut hq, effects, &made_up), []);
    assert!(dialog(&hq).half_way.is_some());

    let again = press(&mut hq, "cmd-enter");
    assert!(
        matches!(again.as_slice(), [Effect::StartSession { .. }]),
        "only the session is started again: {again:?}"
    );
    assert_eq!(press(&mut hq, "cmd-enter"), []);
}

#[test]
fn a_refused_workspace_is_said_in_a_toast_once_its_dialog_is_closed() {
    let made_up = fixtures::MadeUp::default();
    let mut hq = over_the_fixtures();
    let effects = press(&mut hq, "n");
    answered(&mut hq, effects, &made_up);
    type_a_name(&mut hq, "login", &made_up);
    let effects = press(&mut hq, "cmd-enter");
    press(&mut hq, "escape");
    assert_eq!(hq.view().toasts.len(), 0);
    answered(&mut hq, effects, &made_up);
    let toasts = hq.view().toasts;
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].toast.title, "gadgets/login was not made");
    assert_eq!(hq.view().start, None);
}

#[test]
fn what_the_next_dialog_starts_with_is_kept_once_a_workspace_is_made() {
    let mut hq = over_the_fixtures();
    let made_up = fixtures::MadeUp::default();
    let effects = press(&mut hq, "n");
    answered(&mut hq, effects, &made_up);
    let open = Command::Start(StartCommand::ToggleMenu {
        of: MenuOf::Session,
    });
    hq.handle(Input::Command(open), morning());
    press(&mut hq, "down");
    press(&mut hq, "down");
    assert_eq!(press(&mut hq, "enter"), []);
    type_a_name(&mut hq, "login", &made_up);

    let effects = press(&mut hq, "cmd-enter");
    assert_eq!(hq.settings().start.session, FirstSession::None);
    assert!(
        matches!(
            effects.as_slice(),
            [Effect::Keep(kept), Effect::StartWorkspace { session: None, .. }]
                if *kept == hq.settings()
        ),
        "{effects:?}"
    );
}

fn choose_factory(hq: &mut Hq, factory: Option<&str>) -> Vec<Effect> {
    let factory = factory.map(|it| it.parse().unwrap());
    let choose = Command::Factories(FactoriesCommand::Choose { factory });
    hq.handle(Input::Command(choose), morning())
}

/// The names of the groups that are listed.
fn groups(hq: &Hq) -> Vec<&str> {
    let groups = hq.view().inbox.groups.iter();
    groups.map(|group| group.id.as_str()).collect()
}

/// The factory that the list is about.
fn factory(hq: &Hq) -> Option<String> {
    let switch = hq.view().switch.expect("there are two factories");
    switch.chosen.map(|it| it.to_string())
}

/// The commit that [`its_stream_says_the_new_commits`] says.
const NEW_COMMIT: &str = "3333333333333333333333333333333333333333";

/// The fixtures with Changes in front of their first workspace, which I read and left for the next one. New commits came
/// since, which nobody says of a change that no selected row names. Hands out the change, and the row of that workspace.
fn left_with_new_commits(beside_its_session: bool) -> (Hq, ChangeRef, RowId) {
    let mut hq = over_the_fixtures();
    let row = open(&hq);
    let selected = hq.view().streams.first().map(|(change, _)| change.clone());
    let change = selected.expect("the selected row names a change");
    open_changes(&mut hq);
    if beside_its_session {
        press(&mut hq, "cmd-shift-right");
    }
    pass(&mut hq, InboxCommand::NextWorkspace, morning());
    // It is a pull request that has no workspace, so none is open.
    let next = {
        let mut tiles = hq.view().inbox.groups.iter().flat_map(|it| it.tiles());
        tiles.find(|tile| tile.selected).map(|tile| tile.id.clone())
    };
    assert_ne!(next.expect("a tile is selected"), row);
    let streams = hq.view().streams;
    assert!(streams.iter().all(|(followed, _)| *followed != change));
    (hq, change, row)
}

/// The stream of `change`, which opened again as I came back, begins.
fn its_stream_says_the_new_commits(hq: &mut Hq, change: &ChangeRef, now: Timestamp) -> Vec<Effect> {
    let begins = Input::Change {
        change: change.clone(),
        message: unread_at(NEW_COMMIT, NEW_COMMIT),
    };
    hq.handle(begins, now)
}

fn pass(hq: &mut Hq, command: InboxCommand, now: Timestamp) -> Vec<Effect> {
    hq.handle(Input::Command(Command::Inbox(command)), now)
}

fn reads(effects: &[Effect], change: &ChangeRef) -> bool {
    let is_it =
        |effect: &Effect| matches!(effect, Effect::MarkRead { change: read, .. } if read == change);
    effects.iter().any(is_it)
}

#[test]
fn passing_a_workspace_whose_changes_are_in_sight_reads_nothing_until_the_selection_rests_there() {
    let (mut hq, change, row) = left_with_new_commits(false);
    let soon = morning() + RESTS_AFTER / 2;

    let comes = pass(&mut hq, InboxCommand::PreviousWorkspace, morning());
    assert_eq!(open(&hq), row);
    assert_eq!(hq.view().tabs.front(), Some(&Tab::Changes));
    assert!(!reads(&comes, &change));
    let said = its_stream_says_the_new_commits(&mut hq, &change, morning());
    assert!(!reads(&said, &change));
    let leaves = pass(&mut hq, InboxCommand::NextWorkspace, soon);
    assert!(!reads(&leaves, &change));
    let later = hq.handle(Input::TimePassed, soon + RESTS_AFTER);
    assert!(!reads(&later, &change), "I only passed it");

    let back = noon();
    pass(&mut hq, InboxCommand::PreviousWorkspace, back);
    its_stream_says_the_new_commits(&mut hq, &change, back);
    let early = hq.handle(Input::TimePassed, back + RESTS_AFTER / 2);
    assert!(!reads(&early, &change));
    let rested = hq.handle(Input::TimePassed, back + RESTS_AFTER);
    assert!(reads(&rested, &change));
}

#[test]
fn a_session_that_i_move_aside_reads_none_of_the_changes_behind_it_until_i_go_there() {
    let (mut hq, change, row) = left_with_new_commits(false);
    // I choose the workspace while its session is in front of Changes.
    pass(&mut hq, InboxCommand::PreviousWorkspace, morning());
    press(&mut hq, "t");
    pass(&mut hq, InboxCommand::NextWorkspace, morning());
    pass(&mut hq, InboxCommand::SelectRow { row }, morning());
    press(&mut hq, "t");
    let said = its_stream_says_the_new_commits(&mut hq, &change, morning());
    assert!(!reads(&said, &change), "its session is in front of them");

    let moves = press(&mut hq, "cmd-shift-right");
    let shown = hq.view().tabs;
    let in_front = shown.panes.iter().filter_map(|pane| pane.front());
    let in_front: Vec<&Tab> = in_front.map(|it| it.tab).collect();
    assert_eq!(in_front, [&Tab::Changes, &Tab::Session(first_session())]);
    assert_eq!(hq.focus(), Focus::Session);
    assert!(!reads(&moves, &change));
    let changes = vec![change.clone()];
    let in_sight = Command::Change(ChangeCommand::WholeInSight { changes });
    let in_sight = hq.handle(Input::Command(in_sight), morning());
    assert!(!reads(&in_sight, &change), "I am in the session");

    assert!(reads(&press(&mut hq, "alt-cmd-left"), &change));
}

#[test]
fn going_into_a_workspace_that_i_was_passing_reads_its_changes_at_once() {
    for key in ["enter", "t"] {
        let (mut hq, change, _) = left_with_new_commits(true);
        pass(&mut hq, InboxCommand::PreviousWorkspace, morning());
        its_stream_says_the_new_commits(&mut hq, &change, morning());
        assert!(reads(&press(&mut hq, key), &change), "{key}");
    }
    let (mut hq, change, row) = left_with_new_commits(true);
    pass(&mut hq, InboxCommand::PreviousWorkspace, morning());
    its_stream_says_the_new_commits(&mut hq, &change, morning());
    let click = InboxCommand::SelectRow { row };
    assert!(reads(&pass(&mut hq, click, morning()), &change), "a click");

    let (mut hq, change, _) = left_with_new_commits(false);
    pass(&mut hq, InboxCommand::PreviousWorkspace, morning());
    its_stream_says_the_new_commits(&mut hq, &change, morning());
    let covered = press(&mut hq, "t");
    assert_eq!(hq.focus(), Focus::Session);
    assert!(!reads(&covered, &change), "its session is in front of them");
}

#[test]
fn a_workspace_that_i_click_back_to_is_read_at_the_commits_that_came_while_i_was_elsewhere() {
    let (mut hq, change, row) = left_with_new_commits(false);

    let clicks = pass(&mut hq, InboxCommand::SelectRow { row }, morning());
    let says = its_stream_says_the_new_commits(&mut hq, &change, morning());
    let says_again = its_stream_says_the_new_commits(&mut hq, &change, noon());

    assert!(!reads(&clicks, &change), "its stream said nothing yet");
    let head = NEW_COMMIT.to_owned();
    assert!(!reads(&says_again, &change), "I opened it once");
    let read = Effect::MarkRead { change, head };
    assert!(says.contains(&read), "{says:?}");
}

/// The commit that [`unread_with_changes_behind`] says.
const OLD_COMMIT: &str = "2222222222222222222222222222222222222222";

/// The fixtures at a workspace whose session is in front, with its change unread at [`OLD_COMMIT`], pushed and here.
fn unread_with_changes_behind() -> (Hq, ChangeRef) {
    let mut hq = over_the_fixtures();
    let selected = hq.view().streams.first().map(|(change, _)| change.clone());
    let change = selected.expect("the selected row names a change");
    let message = unread_at(OLD_COMMIT, OLD_COMMIT);
    let said = Input::Change {
        change: change.clone(),
        message,
    };
    let said = hq.handle(said, morning());
    assert!(!reads(&said, &change), "its session is in front");
    (hq, change)
}

#[test]
fn a_change_whose_stream_ended_is_read_once_that_says_again_how_it_stands() {
    let ends: [fn(ChangeRef) -> Input; 3] = [
        |change| Input::ChangeEnded { change },
        |change| Input::ChangeRefused {
            change,
            refusal: Refusal::NotKnown,
        },
        |change| Input::ChangeRefused {
            change,
            refusal: Refusal::NotServed,
        },
    ];
    for end in ends {
        let (mut hq, change) = unread_with_changes_behind();
        hq.handle(end(change.clone()), morning());

        let opened = open_changes(&mut hq);
        let says = its_stream_says_the_new_commits(&mut hq, &change, noon());

        assert!(!reads(&opened, &change), "{opened:?}");
        let head = NEW_COMMIT.to_owned();
        let read = Effect::MarkRead { change, head };
        assert!(says.contains(&read), "{says:?}");
    }
}

#[test]
fn a_change_is_read_at_no_head_of_the_other_kind_until_its_stream_says_how_i_stand_with_that() {
    let (mut hq, change) = unread_with_changes_behind();
    let counts = InboxCommand::CountUnread {
        counts: UnreadCounts::Here,
    };
    let switched = pass(&mut hq, counts, morning());
    let follows = |effect: &Effect| matches!(effect, Effect::LookAt { .. });
    assert!(switched.iter().any(follows), "{switched:?}");

    let opened = open_changes(&mut hq);
    let says = its_stream_says_the_new_commits(&mut hq, &change, noon());

    assert!(!reads(&opened, &change), "{opened:?}");
    let head = NEW_COMMIT.to_owned();
    let read = Effect::MarkRead { change, head };
    assert!(says.contains(&read), "{says:?}");
}

#[test]
fn a_factory_that_i_choose_lists_its_projects_and_says_that_another_one_needs_me() {
    let mut hq = over_the_fixtures();
    assert_eq!(hq.view().switch, None, "the fleet said nothing yet");
    hq.handle(Input::Fleet(fixtures::fleet()), morning());
    assert_eq!(groups(&hq), ["project:gadgets", "project:platform"]);
    let all = hq.view().inbox.need_me;
    let switch = hq.view().switch.expect("there are two factories");
    assert!(!switch.another_needs_me);
    let need_me: Vec<usize> = switch.lines.iter().map(|it| it.need_me).collect();
    assert_eq!(need_me[0], all);
    assert_eq!(need_me[1] + need_me[2], all);

    let toggle = Command::Shell(ShellCommand::ToggleFactories);
    hq.handle(Input::Command(toggle), morning());
    assert_eq!(hq.view().factories, Panel::Shown);
    let effects = choose_factory(&mut hq, Some("workshop"));
    assert_eq!(hq.view().factories, Panel::Hidden);
    assert_eq!(hq.focus(), Focus::Commands);
    assert_eq!(groups(&hq), ["project:platform"]);
    assert_eq!(hq.view().inbox.need_me, need_me[2]);
    assert!(hq.view().switch.is_some_and(|it| it.another_needs_me));
    let reads = |effect: &Effect| matches!(effect, Effect::MarkRead { .. });
    assert!(!effects.iter().any(reads), "a switch reads nothing");
}

#[test]
fn opening_something_of_another_factory_in_the_palette_switches_there() {
    let mut hq = over_the_fixtures();
    hq.handle(Input::Fleet(fixtures::fleet()), morning());
    choose_factory(&mut hq, Some("acme"));

    press(&mut hq, "cmd-k");
    typed(&mut hq, "factory:");
    assert_eq!(
        under(&hq, "Commands"),
        ["Factory: all", "Factory: workshop"]
    );
    typed(&mut hq, "backup-resume");
    assert_eq!(under(&hq, "Workspaces"), ["backup-resume"]);
    press(&mut hq, "enter");

    assert_eq!(factory(&hq).as_deref(), Some("workshop"));
    assert_eq!(groups(&hq), ["project:platform"]);
    let mut tiles = hq.view().inbox.groups.iter().flat_map(|it| it.tiles());
    let selected = tiles.find(|tile| tile.selected);
    assert_eq!(selected.map(|it| it.title.as_str()), Some("backup-resume"));
}

#[test]
fn work_that_i_start_nowhere_starts_in_the_factory_that_the_list_is_about() {
    let mut hq = that_lays_out_itself();
    hq.handle(Input::Fleet(fixtures::fleet()), morning());
    choose_factory(&mut hq, Some("workshop"));
    let effects = press(&mut hq, "n");
    let made_up = fixtures::MadeUp::default();
    assert_eq!(answered(&mut hq, effects, &made_up), []);
    assert_eq!(dialog(&hq).project, "platform");
}

#[test]
fn the_size_of_the_text_of_the_terminals_is_kept_with_every_setting() {
    let mut hq = over_the_fixtures();
    let larger = Command::Terminal(TerminalCommand::ZoomIn);
    let kept = hq.handle(Input::Command(larger), noon());
    assert_eq!(kept, [Effect::Keep(hq.settings())]);
    let zoom = hq.settings().terminal_zoom;
    assert_ne!(zoom, Zoom::ACTUAL);

    // Another setting that changes later leaves it as it is.
    let mut started = Hq::with_settings(hq.settings());
    let tree = Command::Change(ChangeCommand::ToggleFileTree);
    started.handle(Input::Command(tree), noon());
    assert_eq!(started.settings().terminal_zoom, zoom);
    assert_eq!(started.settings().change.zoom, Zoom::ACTUAL);
}

/// The fixtures with my mail and the place that has it in front.
fn at_my_mail() -> Hq {
    let mut hq = over_the_fixtures();
    let made_up = &mut fixtures::MadeUp::default();
    let sessions = Input::Sessions(fixtures::sessions_at(morning()));
    does(&mut hq, sessions, made_up);
    does(&mut hq, Input::Mail(fixtures::mail_at(morning())), made_up);
    let place = ShellCommand::Show(Screen::WalkieTalkie);
    does(&mut hq, Input::Command(Command::Shell(place)), made_up);
    hq
}

/// Takes in `input`, and what comes of each effect of it.
fn does(hq: &mut Hq, input: Input, made_up: &mut fixtures::MadeUp) {
    for effect in hq.handle(input, morning()) {
        for answer in made_up.answers(effect, morning()) {
            does(hq, answer, made_up);
        }
    }
}

fn in_the_mail(hq: &mut Hq, command: MailCommand) -> Vec<Effect> {
    hq.handle(Input::Command(Command::Mail(command)), morning())
}

/// Has the last message of the open safehouse on the screen.
fn sees_the_last_message(hq: &mut Hq) -> Vec<Effect> {
    let open = hq.view().mail.open.as_ref().expect("a safehouse is open");
    let seen = MailCommand::InView {
        safehouse: open.id.clone(),
        up_to: open.messages.last().map(|it| it.position),
        whole: open.messages.iter().map(|it| it.position).collect(),
    };
    in_the_mail(hq, seen)
}

/// The same as [`at_my_mail`], with what it opens on the screen.
fn sees_my_mail() -> Hq {
    let mut hq = at_my_mail();
    sees_the_last_message(&mut hq);
    hq
}

fn marks(effects: &[Effect]) -> usize {
    let marks = effects.iter();
    marks
        .filter(|it| matches!(it, Effect::MarkMail { .. }))
        .count()
}

#[test]
fn the_place_of_my_mail_covers_the_tabs_and_has_the_keys_until_i_leave_it() {
    let mut hq = at_my_mail();
    let view = hq.view();
    assert_eq!(view.front, Screen::WalkieTalkie);
    assert_eq!(view.keys_in, Area::Main);
    let open = view.mail.open.as_ref().expect("the first one is open");
    assert_eq!(open.messages.len(), 4);
    assert_eq!(open.opens_at, Some(OpensAt::Unread(2)));

    let next = Command::Mail(MailCommand::Next);
    assert_eq!(hq.command_for("j"), Some(next));
    assert_eq!(hq.command_for("alt-f"), None, "it is about the files");
    assert_eq!(hq.command_for("cmd-1"), None, "it is about a tab");
    let start = Command::Inbox(InboxCommand::StartWork);
    assert_eq!(hq.command_for("n"), Some(start));

    press(&mut hq, "escape");
    assert_eq!(hq.view().front, Screen::Workspace);
    assert_eq!(hq.view().mail.list, None);
    assert_eq!(hq.view().keys_in, Area::List, "they were there");
}

#[test]
fn a_workspace_that_i_select_covers_the_place_also_when_it_was_selected() {
    let mut hq = at_my_mail();
    let row = open(&hq);

    for command in [InboxCommand::SelectRow { row }, InboxCommand::NextRow] {
        let place = ShellCommand::Show(Screen::WalkieTalkie);
        hq.handle(Input::Command(Command::Shell(place)), morning());
        let to_the_list = ShellCommand::Tabs(TabCommand::GoToTheList);
        hq.handle(Input::Command(Command::Shell(to_the_list)), morning());
        assert_eq!(hq.view().front, Screen::WalkieTalkie);

        hq.handle(Input::Command(Command::Inbox(command)), morning());
        assert_eq!(hq.view().front, Screen::Workspace);
        assert_eq!(hq.view().keys_in, Area::List);
    }
}

#[test]
fn the_search_of_the_mail_has_the_keys_and_escape_ends_it_before_the_place() {
    let mut hq = at_my_mail();
    press(&mut hq, "/");
    assert_eq!(hq.view().focus, Focus::TextInPlace);
    assert_eq!(hq.command_for("j"), None, "it is a letter");

    press(&mut hq, "escape");
    assert_eq!(hq.view().focus, Focus::Tab);
    assert_eq!(hq.view().front, Screen::WalkieTalkie);
}

#[test]
fn g_and_w_go_to_the_workspace_of_the_open_safehouse() {
    let mut hq = at_my_mail();
    assert_eq!(hq.key("g", morning()), Pressed::Waits);
    let Pressed::Runs(command) = hq.key("w", morning()) else {
        panic!("G and W run a command");
    };
    hq.handle(Input::Command(command), morning());

    let view = hq.view();
    assert_eq!(view.front, Screen::Workspace);
    let mut tiles = view.inbox.groups.iter().flat_map(|it| it.tiles());
    let selected = tiles.find(|it| it.selected).expect("a tile is selected");
    assert_eq!(selected.title, "spike");
}

/// The questions over the fixtures, in front, with my mail behind them.
fn at_the_questions(made_up: &mut fixtures::MadeUp) -> Hq {
    let mut hq = with_what_agents_ask(fixtures::QuestionsScene::EachKind, made_up);
    keys(&mut hq, &["g", "h", "enter"], morning(), made_up);
    assert_eq!(hq.view().front, Screen::Questions);
    hq
}

fn with_what_agents_ask(scene: fixtures::QuestionsScene, made_up: &mut fixtures::MadeUp) -> Hq {
    let mut hq = over_the_fixtures();
    let sessions = Input::Sessions(fixtures::sessions_at(morning()));
    let mail = Input::Mail(fixtures::mail_at(morning()));
    for said in [sessions, mail].into_iter().chain(scene.at(morning())) {
        does(&mut hq, said, made_up);
    }
    hq
}

/// Presses each of `keys` at `now`, and takes in what comes of it.
fn keys(hq: &mut Hq, keys: &[&str], now: Timestamp, made_up: &mut fixtures::MadeUp) {
    for key in keys {
        if let Pressed::Runs(command) = hq.key(key, now) {
            for effect in hq.handle(Input::Command(command), now) {
                for answer in made_up.answers(effect, now) {
                    does(hq, answer, made_up);
                }
            }
        }
    }
}

#[test]
fn the_word_hotline_counts_the_questions_that_are_open_and_leads_to_them() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = with_what_agents_ask(fixtures::QuestionsScene::EachKind, made_up);
    let many = komrade_hq_questions::fixtures::open_at(morning()).len();
    assert_eq!(hq.view().inbox.hotline, many);

    let word = Command::Inbox(InboxCommand::OpenHotline);
    hq.handle(Input::Command(word), morning());
    assert_eq!(hq.view().front, Screen::Questions);
    assert_eq!(hq.view().questions.rows.len(), many);

    hq.handle(Input::MailRefused(Refusal::NotServed), noon());
    assert_eq!(hq.view().inbox.hotline, many, "they are no mail");
}

#[test]
fn an_older_daemon_serves_no_questions_and_nobody_keeps_what_was_decided() {
    let mut hq = Hq::new();
    hq.handle(Input::WindowOpened, morning());
    let not_known = |hq: &Hq| hq.view().questions.not_known;
    assert_eq!(not_known(&hq), Some(NotKnown::NotSaidYet));
    hq.handle(Input::QuestionsRefused(Refusal::NotServed), morning());
    assert_eq!(not_known(&hq), Some(NotKnown::NotServed));
    let made_up = &mut fixtures::MadeUp::default();
    keys(&mut hq, &["g", "h"], morning(), made_up);
    let read = api::ReadLog::default();
    let Pressed::Runs(command) = hq.key("a", noon()) else {
        panic!("it shows what is decided")
    };
    let effects = hq.handle(Input::Command(command), noon());
    assert!(effects.contains(&Effect::ReadLog(read.clone())));
    let said = LogSaid::NotServed;
    let read = QuestionsInput::LogRead { read, said };
    hq.handle(Input::Questions(read), noon());
    assert_eq!(hq.view().questions.kept, Kept::NotYet);
}

#[test]
fn escape_goes_from_a_question_to_the_table_and_from_there_to_where_i_was() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_questions(made_up);
    let look = |hq: &Hq| hq.view().questions.look;
    assert_eq!(look(&hq), Look::WithTheQuestion);
    keys(&mut hq, &["escape"], noon(), made_up);
    assert_eq!(
        (hq.view().front, look(&hq)),
        (Screen::Questions, Look::Table)
    );
    keys(&mut hq, &["escape"], noon(), made_up);
    assert_eq!(hq.view().front, Screen::Workspace);
}

/// A daemon that says that this question of the fixtures is open.
fn says_open(ids: &[&str]) -> Input {
    let questions = ids.iter().map(|id| api::OpenQuestion {
        question: api::Question {
            id: komrade_hq_questions::fixtures::id_of(id),
            asker: api::Asker {
                session: SessionId::from("0099aabb"),
                address: None,
                helper: None,
            },
            refs: Vec::new(),
            standing: api::Standing::StandsStill,
            facts: api::Facts::default(),
            code: vec![],
            asked: api::Asked::Choice {
                parts: vec![api::Part {
                    text: QuestionText::new("Go on?"),
                    title: None,
                    choices: vec![api::Choice {
                        answer: QuestionText::new("Yes"),
                        leads_to: None,
                    }],
                    background: None,
                    advice: None,
                    pick: api::Pick::One,
                    is_cut: false,
                }],
            },
            asked_at: morning(),
        },
        sent: None,
        answered: api::AnsweredWhere::Here,
    });
    Input::QuestionsSaid(StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::new(1),
        state: api::OpenQuestions {
            questions: questions.collect(),
            ..api::OpenQuestions::default()
        },
    }))
}

#[test]
fn an_answer_waits_while_the_daemon_is_away_and_leaves_once_it_says_that_the_question_is_open() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = Hq::new();
    hq.handle(Input::WindowOpened, morning());
    hq.handle(says_open(&["a"]), morning());
    assert_eq!(hq.view().inbox.hotline, 1);
    keys(&mut hq, &["g", "h", "enter"], morning(), made_up);
    keys(&mut hq, &["1"], noon(), made_up);

    let ended = hq.handle(Input::QuestionsEnded, noon());
    assert_eq!(ended, [Effect::FollowQuestions]);
    let is_sent = |effects: &[Effect]| {
        let mut effects = effects.iter();
        effects.any(|it| matches!(it, Effect::Answer { .. }))
    };
    let later = noon() + LEAVES_AFTER;
    keys(&mut hq, &["escape", "escape"], noon(), made_up);
    assert!(!is_sent(&hq.handle(Input::TimePassed, later)));
    let leaves = hq.view().questions.leaves.as_ref();
    let is = leaves.map(|it| it.mine.is.clone());
    assert_eq!(is, Some(AnswerIs::Held(Holds::NotHeard)), "it is told");
    assert!(is_sent(&hq.handle(says_open(&["a"]), later)));
    assert_eq!(hq.view().questions.leaves, None);
}

#[test]
fn a_window_that_never_heard_a_daemon_says_that_none_answers_and_not_that_it_asks() {
    let mut hq = Hq::new();
    hq.handle(Input::WindowOpened, morning());
    let not_known = |hq: &Hq| hq.view().questions.not_known;
    assert_eq!(not_known(&hq), Some(NotKnown::NotSaidYet));
    hq.handle(Input::QuestionsRefused(Refusal::Unreachable), morning());
    assert_eq!(not_known(&hq), Some(NotKnown::NoDaemon { as_of: None }));
    hq.handle(Input::QuestionsRefused(Refusal::Closed), morning());
    assert_eq!(not_known(&hq), Some(NotKnown::NotSaidYet), "one answers");
}

#[test]
fn the_hotline_and_the_briefing_say_no_silence_while_no_daemon_answers() {
    for place in ["h", "b"] {
        let made_up = &mut fixtures::MadeUp::default();
        let mut hq = Hq::new();
        hq.handle(Input::WindowOpened, morning());
        hq.handle(says_open(&[]), morning());
        keys(&mut hq, &["g", place], morning(), made_up);
        let not_known = |hq: &Hq| hq.view().questions.not_known;
        assert_eq!(not_known(&hq), None, "{place}");

        hq.handle(Input::QuestionsEnded, noon());
        let as_of = Some(noon());
        let connecting = Some(NotKnown::Connecting { as_of });
        assert_eq!(not_known(&hq), connecting, "{place}");
        let later = noon() + TimeDelta::minutes(5);
        hq.handle(Input::QuestionsRefused(Refusal::Closed), later);
        assert_eq!(not_known(&hq), connecting, "{place}");
        hq.handle(Input::QuestionsRefused(Refusal::Unreachable), later);
        let no_daemon = Some(NotKnown::NoDaemon { as_of });
        assert_eq!(not_known(&hq), no_daemon, "{place}");

        hq.handle(says_open(&[]), noon());
        assert_eq!(not_known(&hq), None, "{place}");
    }
}

/// The daemon slept as well, so its stream is alive and has nothing to say.
#[test]
fn an_answer_that_a_sleeping_machine_held_leaves_with_a_new_word_of_the_daemon() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = Hq::new();
    hq.handle(Input::WindowOpened, morning());
    hq.handle(says_open(&["a"]), morning());
    keys(&mut hq, &["g", "h", "enter"], morning(), made_up);
    keys(&mut hq, &["1"], noon(), made_up);

    let awake = noon() + TimeDelta::hours(1);
    assert_eq!(
        hq.handle(Input::TimePassed, awake),
        [Effect::FollowQuestions]
    );
    let again = hq.handle(Input::TimePassed, awake + TimeDelta::seconds(1));
    assert_eq!(again, [], "it is asked for once");

    let said = hq.handle(says_open(&["a"]), awake + TimeDelta::seconds(2));
    assert!(said.iter().any(|it| matches!(it, Effect::Answer { .. })));
}

#[test]
fn after_a_sleep_a_snapshot_that_comes_first_sends_what_was_held_once_and_opens_no_stream() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = Hq::new();
    hq.handle(Input::WindowOpened, morning());
    hq.handle(says_open(&["a"]), morning());
    keys(&mut hq, &["g", "h", "enter"], morning(), made_up);
    keys(&mut hq, &["1"], noon(), made_up);

    let awake = noon() + TimeDelta::hours(1);
    let said = hq.handle(says_open(&["a"]), awake);
    assert!(
        matches!(said.as_slice(), [Effect::Answer { .. }]),
        "{said:?}"
    );
    let after = hq.handle(Input::TimePassed, awake + TimeDelta::seconds(1));
    assert_eq!(after, []);
}

#[test]
fn after_a_sleep_a_stream_that_is_being_opened_is_not_opened_again_and_its_first_word_sends_once() {
    for refused in [None, Some(Refusal::Unreachable)] {
        let made_up = &mut fixtures::MadeUp::default();
        let mut hq = Hq::new();
        hq.handle(Input::WindowOpened, morning());
        hq.handle(says_open(&["a"]), morning());
        keys(&mut hq, &["g", "h", "enter"], morning(), made_up);
        keys(&mut hq, &["1"], noon(), made_up);
        hq.handle(Input::QuestionsEnded, noon());
        if let Some(refusal) = refused {
            hq.handle(Input::QuestionsRefused(refusal), noon());
        }

        let awake = noon() + TimeDelta::hours(1);
        assert_eq!(hq.handle(Input::TimePassed, awake), [], "{refused:?}");
        let said = hq.handle(says_open(&["a"]), awake + TimeDelta::seconds(1));
        let is_once = matches!(said.as_slice(), [Effect::Answer { .. }]);
        assert!(is_once, "{refused:?}: {said:?}");
        let after = hq.handle(Input::TimePassed, awake + TimeDelta::seconds(2));
        assert_eq!(after, [], "{refused:?}");
    }
}

/// The same, of which `over` ended without an answer.
fn says_over(ids: &[&str], over: &str) -> Input {
    let mut said = says_open(ids);
    let ended = says_open(&[over]);
    let (
        Input::QuestionsSaid(StreamMessage::Snapshot(said_now)),
        Input::QuestionsSaid(StreamMessage::Snapshot(ended)),
    ) = (&mut said, ended)
    else {
        panic!("both are snapshots")
    };
    let ended = ended.state.questions.into_iter().map(|it| api::Over {
        changes: Vec::new(),
        question: it.question,
        sent: None,
        how: api::How::WentOn,
        at: noon(),
    });
    said_now.state.over.extend(ended);
    said
}

#[test]
fn an_answer_whose_question_is_over_when_the_daemon_is_back_is_not_sent() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = Hq::new();
    hq.handle(Input::WindowOpened, morning());
    hq.handle(says_open(&["a", "b"]), morning());
    keys(&mut hq, &["g", "h", "enter"], morning(), made_up);
    keys(&mut hq, &["1"], noon(), made_up);
    hq.handle(Input::QuestionsEnded, noon());

    let effects = hq.handle(says_over(&["b"], "a"), noon() + LEAVES_AFTER);
    assert!(!effects.iter().any(|it| matches!(it, Effect::Answer { .. })));
    let toasts = hq.view().toasts;
    assert!(
        toasts
            .iter()
            .any(|it| it.toast.title == "Your answer was not sent")
    );
}

#[test]
fn what_i_type_goes_to_no_terminal_and_to_no_other_question_when_mine_ends() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = Hq::new();
    hq.handle(Input::WindowOpened, morning());
    hq.handle(says_open(&["a", "b"]), morning());
    keys(&mut hq, &["g", "h", "enter"], morning(), made_up);
    keys(&mut hq, &["m"], noon(), made_up);
    assert_eq!(hq.focus(), Focus::TextInPlace);

    hq.handle(says_over(&["b"], "a"), noon());
    let later = noon() + TimeDelta::seconds(5);
    for key in ["t", "j", "k", "d", "1", "l", "enter"] {
        if let Pressed::Runs(command) = hq.key(key, later) {
            let effects = hq.handle(Input::Command(command), later);
            assert_eq!(effects, [], "{key}");
        }
        assert_eq!(hq.focus(), Focus::TextInPlace, "{key}");
    }
    let questions = hq.view().questions;
    assert_eq!(questions.place_of_the_selected(), Some(0));
    assert!(questions.rows.iter().all(|it| it.mine.is_none()));

    keys(&mut hq, &["escape"], later, made_up);
    assert_eq!(hq.focus(), Focus::Tab);
}

#[test]
fn the_same_keys_and_escape_go_back_from_the_questions() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_questions(made_up);
    keys(&mut hq, &["g", "h"], noon(), made_up);
    assert_eq!(hq.view().front, Screen::Workspace);
    keys(&mut hq, &["g", "h"], noon(), made_up);
    keys(&mut hq, &["escape"], noon(), made_up);
    assert_eq!(hq.view().front, Screen::Workspace);
}

#[test]
fn the_keys_stay_in_the_questions_as_the_list_of_the_workspaces_is_not_next_to_them() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_questions(made_up);
    let list = hq.view().list;
    let selected = hq.view().questions.selected.clone();
    keys(&mut hq, &["cmd-l", "\\", "j"], noon(), made_up);
    assert_eq!(hq.view().front, Screen::Questions);
    assert_eq!(hq.view().keys_in, Area::Main);
    assert_eq!(hq.view().list, list);
    assert_ne!(hq.view().questions.selected, selected);
}

/// In the questions, at the first one of which `is_it` holds.
fn at_one_of_the_questions(
    is_it: impl Fn(&komrade_hq_questions::RowView) -> bool,
    made_up: &mut fixtures::MadeUp,
) -> (Hq, SessionId) {
    let mut hq = at_the_questions(made_up);
    let row = hq.view().questions.rows.iter().find(|it| is_it(it));
    let question = row.expect("the fixtures have one").question.clone();
    let go = Command::Questions(QuestionsCommand::GoTo(question.id));
    does(&mut hq, Input::Command(go), made_up);
    (hq, question.asker.session)
}

#[test]
fn t_goes_to_the_tab_of_the_session_that_asks_a_question_or_for_a_permission() {
    let made_up = &mut fixtures::MadeUp::default();
    let of_the_backup = |it: &komrade_hq_questions::RowView| {
        it.question.asker.session == SessionId::from("0099aabb")
    };
    let a_permission = |it: &komrade_hq_questions::RowView| it.question.kind() == Kind::Permission;
    let asks: [&dyn Fn(&komrade_hq_questions::RowView) -> bool; 2] =
        [&of_the_backup, &a_permission];
    for asks in asks {
        let (mut hq, session) = at_one_of_the_questions(asks, made_up);
        keys(&mut hq, &["t"], noon(), made_up);

        let view = hq.view();
        assert_eq!(view.front, Screen::Workspace);
        let at = view.tabs.panes.iter().filter_map(|it| it.front());
        let at: Vec<_> = at.map(|it| it.tab.clone()).collect();
        assert_eq!(at, [Tab::Session(session)]);
    }
}

#[test]
fn t_opens_my_terminal_for_a_session_in_no_workspace_and_the_questions_stay() {
    let made_up = &mut fixtures::MadeUp::default();
    let of_no_workspace = |it: &komrade_hq_questions::RowView| {
        it.question.asker.session == SessionId::from("a1b2c3d4")
    };
    let (mut hq, asks) = at_one_of_the_questions(of_no_workspace, made_up);
    let go = Command::Questions(QuestionsCommand::GoToSession);
    let effects = hq.handle(Input::Command(go), noon());
    let opened = effects.iter().find_map(|it| match it {
        Effect::OpenSession { session } => Some(session.id.clone()),
        _ => None,
    });
    assert_eq!(opened, Some(asks));
    assert_eq!(hq.view().front, Screen::Questions);
}

#[test]
fn b_shows_the_question_that_i_am_at_in_the_briefing_and_goes_back_to_where_i_ended() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_questions(made_up);
    keys(&mut hq, &["j", "b"], morning(), made_up);
    assert_eq!(hq.view().front, Screen::Briefing);
    let ids: Vec<_> = hq
        .view()
        .questions
        .rows
        .iter()
        .map(|it| it.question.id.clone())
        .collect();
    let at = |hq: &Hq| hq.view().questions.selected.clone();
    assert_eq!(at(&hq).as_ref(), Some(&ids[1]));

    for back in ["b", "escape"] {
        keys(&mut hq, &["j", back], noon(), made_up);
        assert_eq!(hq.view().front, Screen::Questions);
        keys(&mut hq, &["b"], noon(), made_up);
    }
    assert_eq!(at(&hq).as_ref(), Some(&ids[3]));
}

#[test]
fn g_b_opens_the_briefing_at_the_first_question_and_escape_goes_back_to_the_workspace() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_questions(made_up);
    keys(&mut hq, &["j", "g", "b"], morning(), made_up);
    let questions = hq.view().questions;
    assert_eq!(hq.view().front, Screen::Briefing);
    assert_eq!(
        questions.selected.as_ref(),
        Some(&questions.rows[0].question.id)
    );

    keys(&mut hq, &["g", "h", "escape", "escape"], morning(), made_up);
    assert_eq!(
        hq.view().front,
        Screen::Workspace,
        "the list does not go back into it"
    );

    keys(&mut hq, &["g", "b"], noon(), made_up);
    assert_eq!(hq.view().behind, Screen::Workspace);
    keys(&mut hq, &["escape"], noon(), made_up);
    assert_eq!(hq.view().front, Screen::Workspace);
}

#[test]
fn an_answer_leaves_after_eight_seconds_and_its_row_is_over() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_questions(made_up);
    let waits = hq.view().questions.waits;
    let first = hq.view().questions.selected.clone();
    keys(&mut hq, &["1"], noon(), made_up);
    let mine = |hq: &Hq| {
        let mut rows = hq.view().questions.rows.iter();
        let row = rows.find(|it| Some(&it.question.id) == first.as_ref());
        row.and_then(|it| it.mine.clone()).map(|it| it.is)
    };
    let leaves_at = noon() + LEAVES_AFTER;
    let held = Holds::Until(leaves_at);
    assert_eq!(mine(&hq), Some(AnswerIs::Held(held)));
    assert_eq!(hq.view().questions.waits, waits - 1);
    assert!(hq.wakes_at().is_some_and(|it| it <= leaves_at));

    let effects = hq.handle(Input::TimePassed, leaves_at);
    let sent = effects.iter().find_map(|it| match it {
        Effect::Answer { question, .. } => Some(ItemId::Question(question.clone())),
        _ => None,
    });
    assert_eq!(sent, first);
    for effect in effects {
        for answer in made_up.answers(effect, leaves_at) {
            hq.handle(answer, leaves_at);
        }
    }
    assert_eq!(mine(&hq), Some(AnswerIs::Sent));
}

#[test]
fn an_answer_is_taken_back_from_a_workspace_and_from_no_terminal() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_questions(made_up);
    let waits = hq.view().questions.waits;
    keys(&mut hq, &["1", "escape", "escape"], noon(), made_up);
    assert_eq!(hq.view().front, Screen::Workspace);
    assert_eq!(hq.view().questions.waits, waits - 1);
    assert!(hq.view().questions.leaves.is_some());
    assert_eq!(
        hq.command_for("cmd-shift-z"),
        None,
        "nothing was taken back"
    );
    keys(&mut hq, &["/"], noon(), made_up);
    assert_eq!(hq.focus(), Focus::Text);
    assert_eq!(hq.command_for("cmd-z"), None, "it is about what I type");
    keys(&mut hq, &["escape", "cmd-k"], noon(), made_up);
    let offers = under(&hq, "Commands");
    assert!(offers.contains(&"Undo") && !offers.contains(&"Redo"));
    keys(&mut hq, &["escape", "cmd-z"], noon(), made_up);
    assert_eq!(hq.view().questions.leaves, None);
    assert_eq!(hq.view().questions.waits, waits);
    assert_eq!(
        hq.command_for("cmd-z"),
        None,
        "nothing is left to take back"
    );
}

#[test]
fn for_five_seconds_after_an_answer_left_the_key_says_that_it_is_too_late() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_questions(made_up);
    keys(&mut hq, &["1", "escape", "escape"], noon(), made_up);
    let left = noon() + LEAVES_AFTER;
    hq.handle(Input::TimePassed, left);

    keys(&mut hq, &["cmd-z"], left, made_up);

    let toasts = hq.view().toasts.iter();
    let toasts: Vec<_> = toasts.map(|it| it.toast.title.as_str()).collect();
    assert_eq!(toasts, ["Too late, it has gone to the agent"]);
    hq.handle(Input::TimePassed, left + komrade_hq_questions::TOO_LATE_FOR);
    assert_eq!(hq.command_for("cmd-z"), None);
}

#[test]
fn an_answer_that_was_not_sent_says_so_with_what_i_wrote() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_questions(made_up);
    keys(&mut hq, &["m"], noon(), made_up);
    assert_eq!(hq.focus(), Focus::TextInPlace);
    let words = QuestionText::new("Ask Yuri first");
    let write = Command::Questions(QuestionsCommand::Write(words));
    does(&mut hq, Input::Command(write), made_up);
    let Some(ItemId::Question(question)) = hq.view().questions.selected.clone() else {
        panic!("I answer a question")
    };
    keys(&mut hq, &["enter"], noon(), made_up);
    assert_eq!(hq.focus(), Focus::Tab, "the keys are commands again");

    let outcome = komrade_hq_questions::AnswerOutcome::EndedOtherwise { counts: None };
    let came = QuestionsInput::Came { question, outcome };
    let left = noon() + LEAVES_AFTER;
    hq.handle(Input::TimePassed, left);
    hq.handle(Input::Questions(came), left);
    let toasts = hq.view().toasts;
    let toast = toasts
        .iter()
        .find(|it| it.toast.title == "Your answer was not sent");
    let toast = toast.expect("it is told");
    assert!(toast.toast.reason.contains("Ask Yuri first"));

    // They are nowhere else, and I may be away from the machine.
    hq.handle(Input::TimePassed, left + TimeDelta::hours(8));
    let toasts = hq.view().toasts;
    let is_it = |it: &str| it == "Your answer was not sent";
    let stays = toasts.iter().any(|it| is_it(&it.toast.title));
    assert!(stays, "a failure stays until I dismiss it");
}

/// Answers the question `a` with 1 at `now`, and has it come to `outcome`.
fn answers_a(hq: &mut Hq, outcome: komrade_hq_questions::AnswerOutcome, now: Timestamp) {
    let made_up = &mut fixtures::MadeUp::default();
    let question = komrade_hq_questions::fixtures::id_of("a");
    let go = QuestionsCommand::GoTo(ItemId::Question(question.clone()));
    hq.handle(Input::Command(Command::Questions(go)), now);
    let rested = now + TimeDelta::seconds(5);
    keys(hq, &["1"], rested, made_up);
    let left = rested + LEAVES_AFTER;
    hq.handle(Input::TimePassed, left);
    let came = QuestionsInput::Came { question, outcome };
    hq.handle(Input::Questions(came), left);
}

fn titles_of_the_toasts(hq: &Hq) -> Vec<String> {
    let toasts = hq.view().toasts;
    toasts.iter().map(|it| it.toast.title.clone()).collect()
}

#[test]
fn nothing_that_is_said_later_takes_the_place_of_an_answer_that_was_not_sent() {
    use komrade_hq_questions::AnswerOutcome;

    let not_sent = "Your answer was not sent";
    let at_two = || {
        let made_up = &mut fixtures::MadeUp::default();
        let mut hq = Hq::new();
        hq.handle(Input::WindowOpened, morning());
        hq.handle(says_open(&["a", "b"]), morning());
        keys(&mut hq, &["g", "h", "enter"], morning(), made_up);
        hq
    };

    // The answer of another window counts, and ends in the mailbox.
    let mut hq = at_two();
    let outcome = AnswerOutcome::EndedOtherwise { counts: None };
    answers_a(&mut hq, outcome, noon());
    let Input::QuestionsSaid(StreamMessage::Snapshot(mut said)) = says_over(&["b"], "a") else {
        panic!("it is a snapshot")
    };
    let mut over = said.state.over.remove(0);
    over.how = api::How::InItsMailbox;
    let change = api::QuestionsChange::QuestionLeft {
        over: Box::new(over),
    };
    let left = StreamMessage::Change(komrade_control_api::Change {
        revision: Revision::new(2),
        change,
    });
    hq.handle(Input::QuestionsSaid(left), noon() + TimeDelta::seconds(20));
    assert_eq!(
        titles_of_the_toasts(&hq),
        [not_sent, "No agent reads it now"]
    );

    // It is refused, and what I say next is too.
    let mut hq = at_two();
    for minute in [0, 1] {
        let reason = "it has two parts".to_owned();
        let refused = AnswerOutcome::Refused { reason };
        answers_a(&mut hq, refused, noon() + TimeDelta::minutes(minute));
    }
    assert_eq!(titles_of_the_toasts(&hq), [not_sent, not_sent]);
}

#[test]
fn a_key_that_is_held_brings_one_question_after_the_other_into_the_briefing() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_questions(made_up);
    keys(&mut hq, &["b", "j"], morning(), made_up);
    assert_eq!(hq.held("j", morning()), Pressed::Done, "one is coming");
    let there = morning() + komrade_hq_questions::COMES_IN;
    assert!(matches!(hq.held("j", there), Pressed::Runs(_)));
    assert!(hq.wakes_at().is_some_and(|at| at <= there));
}

#[test]
fn escape_comes_back_to_my_mail_when_i_went_to_the_questions_from_there() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_my_mail();
    keys(&mut hq, &["g", "h"], morning(), made_up);
    assert_eq!(hq.view().front, Screen::Questions);
    assert_eq!(hq.view().behind, Screen::WalkieTalkie);
    keys(&mut hq, &["escape"], noon(), made_up);
    assert_eq!(hq.view().front, Screen::WalkieTalkie);
}

#[test]
fn a_second_enter_does_nothing_right_after_the_one_that_left_the_silence() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = with_what_agents_ask(fixtures::QuestionsScene::Silence, made_up);
    assert_eq!(hq.view().inbox.hotline, 0);
    keys(&mut hq, &["g", "h", "enter"], morning(), made_up);
    assert_eq!(hq.view().front, Screen::Workspace);

    let quick = morning() + TimeDelta::milliseconds(900);
    assert_eq!(hq.key("enter", quick), Pressed::Done);
    assert_ne!(hq.key("enter", noon()), Pressed::Done);
}

#[test]
fn a_key_for_a_question_that_closed_by_itself_does_not_send_my_draft_in_the_briefing() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = with_what_agents_ask(fixtures::QuestionsScene::EachKind, made_up);
    let row = open(&hq);
    keys(&mut hq, &["g", "b"], morning(), made_up);
    for command in [
        QuestionsCommand::EnterField,
        QuestionsCommand::Write(QuestionText::new("Not yet")),
    ] {
        hq.handle(Input::Command(Command::Questions(command)), morning());
    }
    let end = komrade_hq_inbox::WorkspaceEnd::Archive;
    let ask = Command::Inbox(InboxCommand::AskToEnd { end });
    hq.handle(Input::Command(ask), morning());
    assert_eq!(hq.focus(), Focus::Menu, "the question has the keys");

    let gone = noon() + TimeDelta::seconds(1);
    hq.handle(with_the_row(&row, |_| None), noon());
    hq.handle(Input::TimePassed, gone);

    assert_ne!(hq.focus(), Focus::Menu, "it closed");
    let sends = Pressed::Runs(Command::Questions(QuestionsCommand::Submit));
    let quick = gone + TimeDelta::milliseconds(300);
    assert_eq!(hq.key("enter", quick), Pressed::Done);
    assert_eq!(hq.held("enter", quick), Pressed::Done);
    assert_eq!(hq.key("enter", gone + TimeDelta::seconds(1)), sends);
}

#[test]
fn a_key_for_a_question_that_closed_by_itself_is_not_typed_in_a_session() {
    let mut hq = over_the_fixtures();
    has_room(&mut hq);
    let attach = attached(&mut hq, &first_session());
    hq.handle(says(attach, StreamSaid::Opened), morning());
    let with_the_session = open(&hq);
    let rows = komrade_hq_inbox::fixtures::changes();
    let select = |row: &RowId| {
        let row = row.clone();
        Input::Command(Command::Inbox(InboxCommand::SelectRow { row }))
    };

    let end = komrade_hq_inbox::WorkspaceEnd::Archive;
    let ask = || Input::Command(Command::Inbox(InboxCommand::AskToEnd { end }));
    let mut others = rows.iter().map(|it| &it.row);
    let can_end = others.any(|row| {
        hq.handle(select(row), morning());
        let open = hq.view().inbox.open.clone();
        if open.is_some_and(|open| open != with_the_session) {
            hq.handle(ask(), morning());
        }
        hq.focus() == Focus::Menu
    });
    assert!(
        can_end,
        "the question whether another workspace ends has the keys"
    );
    let other = open(&hq);
    hq.handle(select(&with_the_session), morning());
    hq.handle(with_the_row(&other, |_| None), noon());
    let gone = noon() + TimeDelta::seconds(1);
    hq.handle(Input::TimePassed, gone);
    press(&mut hq, "cmd-1");
    assert_eq!(hq.focus(), Focus::Session);

    let enter = || {
        Input::Terminal(TerminalInput::Typed {
            text: "\r".to_owned(),
        })
    };
    let writes = |effects: &[Effect]| effects.iter().any(|it| matches!(it, Effect::Write { .. }));
    let quick = gone + TimeDelta::milliseconds(300);
    assert!(!writes(&hq.handle(enter(), quick)));
    assert!(writes(&hq.handle(enter(), gone + TimeDelta::seconds(1))));
}

/// The request and the body of the one reply among `effects`.
fn reply_of(effects: &[Effect]) -> (RequestNumber, &str) {
    let mut replies = effects.iter().filter_map(|effect| match effect {
        Effect::Reply { request, body, .. } => Some((*request, body.as_str())),
        _ => None,
    });
    let reply = replies.next().expect("a reply");
    assert_eq!(replies.next(), None);
    reply
}

/// How the one draft of the open safehouse stands.
fn standing(hq: &Hq) -> Standing {
    let open = hq.view().mail.open.as_ref().expect("a safehouse is open");
    open.replies[0].draft.standing.clone()
}

fn comes_of(hq: &mut Hq, request: RequestNumber, outcome: AnswerOutcome) -> Vec<Effect> {
    let answered = RepliesInput::Answered { request, outcome };
    hq.handle(Input::Replies(answered), morning())
}

/// Sends a reply to a message of the fixtures, whichever feature I do it in.
fn sends_a_reply(hq: &mut Hq) -> Vec<Effect> {
    let message: MessageId = "msg-7f3a9c-816".parse().unwrap();
    let write = ReplyCommand::Write {
        message: message.clone(),
        words: MailText::new("Yes"),
    };
    hq.handle(Input::Replies(RepliesInput::Command(write)), morning());
    let send = ReplyCommand::Send { message };
    hq.handle(Input::Replies(RepliesInput::Command(send)), morning())
}

#[test]
fn a_reply_that_no_agent_reads_now_says_so_and_one_that_is_read_says_nothing() {
    let session = || "claude@kp/0.19/api".parse().unwrap();
    for (reaches, title) in [
        (Reaches::Session { session: session() }, None),
        (
            Reaches::NoAgent { session: session() },
            Some("No agent reads it now"),
        ),
    ] {
        let mut hq = at_my_mail();
        let effects = sends_a_reply(&mut hq);
        let request = reply_of(&effects).0;
        comes_of(&mut hq, request, AnswerOutcome::Sent { reaches });

        let titles: Vec<_> = hq.view().toasts.iter().map(|it| &it.toast.title).collect();
        assert_eq!(titles, Vec::from_iter(title));
    }
}

#[test]
fn what_may_be_sent_goes_out_again_once_the_daemon_is_heard_or_after_a_while() {
    let mut hq = at_my_mail();
    let effects = sends_a_reply(&mut hq);
    let first = reply_of(&effects);
    let not_known = || AnswerOutcome::NotKnown {
        reason: "it gave no answer".to_owned(),
    };
    comes_of(&mut hq, first.0, not_known());

    let heard = hq.handle(Input::Mail(fixtures::mail_at(morning())), morning());
    assert_eq!(reply_of(&heard), first);

    comes_of(&mut hq, first.0, not_known());
    let at = morning() + komrade_hq_mail::replies::ASKS_AGAIN_AFTER;
    assert!(hq.wakes_at().is_some_and(|it| it <= at));
    assert_eq!(reply_of(&hq.handle(Input::TimePassed, at)), first);
}

#[test]
fn a_reply_that_i_write_in_a_safehouse_is_sent_and_says_why_when_it_was_not() {
    let mut hq = sees_my_mail();
    press(&mut hq, "m");
    let words = MailText::new("A counter for each partition");
    in_the_mail(&mut hq, MailCommand::Write { words });

    let effects = press(&mut hq, "enter");

    let (request, body) = reply_of(&effects);
    assert_eq!(body, "A counter for each partition");
    assert_eq!(standing(&hq), Standing::Sending);
    let reason = "nobody listens".to_owned();
    let not_asked = AnswerOutcome::NotAsked {
        reason: reason.clone(),
    };
    comes_of(&mut hq, request, not_asked);
    assert_eq!(standing(&hq), Standing::NotSent { reason });
}

#[test]
fn the_field_of_a_reply_has_the_keys_until_i_leave_it() {
    let mut hq = at_my_mail();
    press(&mut hq, "m");
    assert_eq!(hq.focus(), Focus::TextInPlace);
    assert_eq!(hq.command_for("j"), None, "it is text");
    assert_eq!(hq.command_for("down"), None, "it is a key of the field");

    press(&mut hq, "escape");
    assert_eq!(hq.focus(), Focus::Tab);
    assert_eq!(hq.view().front, Screen::WalkieTalkie);

    press(&mut hq, "m");
    let elsewhere = ShellCommand::Show(Screen::Workspace);
    hq.handle(Input::Command(Command::Shell(elsewhere)), morning());
    assert_ne!(hq.focus(), Focus::TextInPlace);
}

#[test]
fn the_palette_over_the_field_leaves_what_i_write_and_gives_the_keys_back() {
    let mut hq = at_my_mail();
    press(&mut hq, "m");
    let words = MailText::new("Not yet");
    let write = Command::Mail(MailCommand::Write { words });
    hq.handle(Input::Command(write), morning());

    press(&mut hq, "cmd-k");
    assert_eq!(hq.focus(), Focus::Menu);
    press(&mut hq, "cmd-k");

    assert_eq!(hq.focus(), Focus::TextInPlace);
    let writes = hq.view().mail.writes().expect("I am still at it");
    assert_eq!(writes.draft.words.as_str(), "Not yet");
}

#[test]
fn what_i_let_go_of_is_on_the_clipboard_and_a_toast_says_so() {
    let mut hq = at_my_mail();
    let effects = sends_a_reply(&mut hq);
    let (request, _) = reply_of(&effects);
    let reason = "it gave no answer".to_owned();
    comes_of(&mut hq, request, AnswerOutcome::NotKnown { reason });

    let message = "msg-7f3a9c-816".parse().unwrap();
    let let_go = RepliesInput::Command(ReplyCommand::LetGo { message });
    let effects = hq.handle(Input::Replies(let_go), morning());

    let text = "Yes".to_owned();
    assert!(effects.contains(&Effect::Copy { text }));
    assert_eq!(hq.view().toasts.len(), 1);
}

#[test]
fn what_was_sent_and_is_damaged_is_said_in_a_toast_and_not_sent_again() {
    let mut hq = at_my_mail();
    let effects = sends_a_reply(&mut hq);
    let (request, _) = reply_of(&effects);

    let reason = "a line is missing".to_owned();
    comes_of(&mut hq, request, AnswerOutcome::Damaged { reason });

    assert_eq!(hq.view().toasts.len(), 1);
    let heard = hq.handle(Input::Mail(fixtures::mail_at(morning())), morning());
    assert!(!heard.iter().any(|it| matches!(it, Effect::Reply { .. })));
}

#[test]
fn a_message_is_read_once_i_chose_it_and_it_was_on_the_screen_of_a_window_in_front() {
    let mut hq = at_my_mail();
    assert_eq!(marks(&in_the_mail(&mut hq, MailCommand::OpenSelected)), 0);

    hq.handle(Input::WindowLeft, morning());
    assert_eq!(marks(&sees_the_last_message(&mut hq)), 0, "behind another");

    assert_eq!(marks(&hq.handle(Input::WindowActivated, noon())), 0);
    assert_eq!(marks(&sees_the_last_message(&mut hq)), 1);
}

#[test]
fn my_mail_that_may_be_old_says_how_its_stream_stands() {
    let mut hq = at_my_mail();
    assert_eq!(hq.view().mail_connection, Connection::Live);

    hq.handle(Input::MailEnded, noon());
    let later = noon() + chrono::TimeDelta::hours(1);
    hq.handle(Input::MailRefused(Refusal::Unreachable), later);

    let view = hq.view();
    assert_eq!(view.mail_connection, Connection::NoDaemon);
    assert_eq!(view.mail_as_of, Some(noon()), "it was live until then");
    assert!(!view.mail.list.as_ref().unwrap().rows.is_empty());
}

#[test]
fn the_mail_and_the_inbox_hear_which_factory_i_chose() {
    let within = Within::Projects(["gadgets".parse().unwrap()].into());
    let chosen = Event::Factories(FactoriesEvent::ListWithin(within.clone()));

    let heard = route(chosen);

    assert!(heard.contains(&Routed::Mail(MailInput::ListWithin(within.clone()))));
    assert!(heard.contains(&Routed::Inbox(InboxInput::ListWithin(within))));
}

/// The titles of the lines of the palette, each with what stands beside it.
fn files_found(hq: &Hq) -> Vec<String> {
    let lines = palette(hq).lines.iter();
    lines
        .map(|line| match line.beside.as_str() {
            "" => line.title.clone(),
            folder => format!("{folder} / {}", line.title),
        })
        .collect()
}

#[test]
fn a_file_that_i_find_by_its_name_opens_in_changes_and_escape_leaves_me_where_i_was() {
    let mut hq = over_the_fixtures();
    press(&mut hq, "t");
    let was = (hq.focus(), hq.view().tabs.front().cloned());
    assert_eq!(was.0, Focus::Session);

    press(&mut hq, "cmd-p");
    assert_eq!(palette(&hq).page, Page::FILES);
    typed(&mut hq, "stream server");
    assert_eq!(files_found(&hq), ["gadgets_server/src / stream.rs"]);
    typed(&mut hq, "nothing like it");
    assert_eq!(files_found(&hq), [] as [&str; 0]);
    assert_eq!(press(&mut hq, "enter"), []);
    assert_eq!(hq.focus(), Focus::Menu, "it stays open");
    press(&mut hq, "escape");
    assert_eq!((hq.focus(), hq.view().tabs.front().cloned()), was);

    press(&mut hq, "cmd-p");
    typed(&mut hq, "stream server");
    press(&mut hq, "enter");
    assert_eq!(hq.view().palette, None);
    assert_eq!(hq.view().tabs.front(), Some(&Tab::Changes));
    assert_eq!(at(&hq), "gadgets_server/src/stream.rs");
}

#[test]
fn a_file_that_did_not_change_is_found_beside_changes_and_selected_in_the_tree() {
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    let was = at(&hq);
    let open = hq.command_for("cmd-p").expect("a key of the palette");
    let effects = hq.handle(Input::Command(open), morning());
    let [Effect::FollowFiles { worktrees }] = &effects[..] else {
        panic!("every file is asked for: {effects:?}");
    };
    assert_eq!(palette(&hq).note.as_deref(), Some("Reading the files…"));
    let worktrees = worktrees.clone();
    let said = fixtures::MadeUp::default().answers(Effect::FollowFiles { worktrees }, morning());
    for said in said {
        hq.handle(said, morning());
    }
    assert_eq!(palette(&hq).note, None);
    assert_eq!(hq.view().side.listing, Listing::Changed, "nothing moved");

    typed(&mut hq, "docs start");
    assert_eq!(files_found(&hq), ["docs / start.md"]);
    let enter = hq.command_for("enter").expect("a key of the palette");
    let effects = hq.handle(Input::Command(enter), morning());
    assert_eq!(effects, [], "the files are followed on as they are");
    assert_eq!(hq.view().side.listing, Listing::Files);
    let side = &hq.view().side;
    let row = side.at.and_then(|at| side.tree.rows.get(at));
    assert!(matches!(row, Some(TreeRow::Unchanged(file)) if file.name == "start.md"));
    assert_eq!(at(&hq), was, "the code stays");
}

#[test]
fn what_i_type_is_looked_for_among_every_file_at_once_and_escape_lets_go_of_them() {
    let mut hq = over_the_fixtures();
    open_changes(&mut hq);
    let command = |hq: &mut Hq, key: &str| {
        let command = hq.command_for(key).expect("the key runs a command");
        hq.handle(Input::Command(command), morning())
    };
    let effects = command(&mut hq, "cmd-p");
    let [Effect::FollowFiles { worktrees }] = &effects[..] else {
        panic!("every file is asked for: {effects:?}");
    };
    let message = StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::new(1),
        state: FileList::Listed {
            paths: (1000..2000).map(|file| format!("{file}.rs")).collect(),
            left_out: 0,
        },
    });
    let (worktree, message) = (worktrees[0].clone(), Box::new(message));
    hq.handle(Input::Files { worktree, message }, morning());
    assert_eq!(palette(&hq).lines.len(), FOUND_AT_MOST);
    assert!(palette(&hq).note.is_some(), "there are more");

    typed(&mut hq, "1999");
    assert_eq!(files_found(&hq), ["1999.rs"]);
    let worktrees = Vec::new();
    let follows_none = Effect::FollowFiles { worktrees };
    assert_eq!(command(&mut hq, "escape"), [follows_none]);
}

fn at_the_journal() -> Hq {
    let mut hq = over_the_fixtures();
    let shows = ShellCommand::Show(Screen::Journal);
    let input = Input::Command(Command::Shell(shows));
    does(&mut hq, input, &mut fixtures::MadeUp::default());
    hq
}

#[test]
fn the_journal_is_followed_only_while_its_place_is_in_front() {
    let mut hq = over_the_fixtures();
    let mut runs = |command| hq.handle(Input::Command(Command::Shell(command)), morning());
    let shows = ShellCommand::Show;
    assert!(runs(shows(Screen::Journal)).contains(&Effect::FollowJournal));
    assert!(runs(shows(Screen::WalkieTalkie)).contains(&Effect::LetGoOfTheJournal));
    assert!(runs(ShellCommand::LeavePlace).contains(&Effect::FollowJournal));
    assert!(runs(ShellCommand::LeavePlace).contains(&Effect::LetGoOfTheJournal));

    let ended = hq.handle(Input::JournalEnded, morning());
    assert_eq!(ended, [], "nobody looks at it");
    let mut hq = at_the_journal();
    assert_eq!(hq.view().journal_connection, Connection::Live);
    let ended = hq.handle(Input::JournalEnded, morning());
    assert_eq!(ended, [Effect::FollowJournal]);
    assert_eq!(hq.view().journal_connection, Connection::Connecting);
    assert!(hq.view().journal.entries.is_some(), "what it said stays");
}

#[test]
fn the_words_of_the_journal_are_typed_in_their_field_and_the_keys_come_back() {
    let mut hq = at_the_journal();
    press(&mut hq, "/");
    assert_eq!(hq.focus(), Focus::TextInPlace);
    assert_eq!(hq.view().keys_in, Area::Main);
    for key in ["j", "a", "x"] {
        assert_eq!(hq.command_for(key), None, "{key} is text");
    }
    press(&mut hq, "enter");
    assert_eq!(hq.focus(), Focus::Tab);
    assert!(hq.view().journal.selected.is_some());
}

#[test]
fn a_menu_of_the_journal_has_the_keys_wherever_they_were_as_the_palette_opened_it() {
    for before in ["/", "cmd-l"] {
        let mut hq = at_the_journal();
        press(&mut hq, before);
        press(&mut hq, "cmd-k");
        typed(&mut hq, "filter the journal by who");
        press(&mut hq, "enter");
        let at = |hq: &Hq| hq.view().journal.menu.as_ref().map(|it| it.at);
        assert_eq!(at(&hq), Some(0), "{before}");
        let row = hq.view().inbox.open.clone();

        press(&mut hq, "j");
        assert_eq!(at(&hq), Some(1), "{before}");
        assert_eq!(hq.view().journal.filter.words, "");
        assert_eq!(hq.view().inbox.open, row);
    }
}

#[test]
fn escape_closes_the_entry_then_leaves_it_and_then_the_journal() {
    let mut hq = at_the_journal();
    assert_eq!(hq.view().keys_in, Area::Main);
    press(&mut hq, "j");
    press(&mut hq, "enter");
    assert!(hq.view().journal.open().is_some());
    press(&mut hq, "escape");
    assert!(hq.view().journal.open().is_none());
    assert!(hq.view().journal.selected.is_some());
    press(&mut hq, "escape");
    assert!(hq.view().journal.selected.is_none());
    assert_eq!(hq.view().front, Screen::Journal);
    press(&mut hq, "escape");
    assert_eq!(hq.view().front, Screen::Workspace);
    assert_eq!(hq.view().journal.entries, None);
}

#[test]
fn an_entry_of_the_journal_leads_to_its_workspace() {
    let mut hq = at_the_journal();
    press(&mut hq, "j");
    assert_eq!(hq.key("g", morning()), Pressed::Waits);
    let Pressed::Runs(goes) = hq.key("w", morning()) else {
        panic!("it goes to the workspace");
    };
    hq.handle(Input::Command(goes), morning());
    assert_eq!(hq.view().front, Screen::Workspace);
    let open = hq.view().tabs.open.map(|it| it.name.clone());
    assert_eq!(open.as_deref(), Some("fail-fetch"));
}

#[test]
fn a_message_of_the_journal_leads_to_its_safehouse_and_back() {
    let made_up = &mut fixtures::MadeUp::default();
    let mut hq = at_the_journal();
    let entries = hq.view().journal.entries.clone().expect("the fixtures");
    let sent = entries
        .iter()
        .find(|it| matches!(it.kind, komrade_journal_client::Kind::MessageSent { .. }));
    let presses = Command::Journal(JournalCommand::Press(sent.expect("one").number));
    hq.handle(Input::Command(presses), morning());
    keys(&mut hq, &["g", "m"], morning(), made_up);

    let view = hq.view();
    assert_eq!(view.front, Screen::WalkieTalkie);
    let open = view.mail.open.as_ref().expect("it is open");
    assert_eq!(open.id.to_string(), "sh-7f3a9c-813");
    assert!(!open.messages.is_empty());
    press(&mut hq, "escape");
    assert_eq!(hq.view().front, Screen::Journal);
}

#[test]
fn a_session_of_the_journal_that_is_gone_leads_to_its_workspace_with_the_keys_in_the_list_and_says_so()
 {
    let mut hq = at_the_journal();
    let entries = hq.view().journal.entries.clone().expect("the fixtures");
    let started = entries
        .iter()
        .find(|it| matches!(it.kind, komrade_journal_client::Kind::SessionStarted));
    let gone = komrade_journal_client::Entry {
        number: entries[0].number.saturating_add(100),
        subject: Some(komrade_journal_client::Subject::Session {
            id: "deadbeef".into(),
            address: Some("claude@platform/0.19/fail-fetch".parse().unwrap()),
        }),
        ..started.expect("one started").clone()
    };
    let press = Command::Journal(JournalCommand::Press(gone.number));
    let entry = Box::new(gone);
    let added = komrade_journal_client::JournalChange::EntryAdded { entry };
    let change = StreamMessage::Change(Change {
        revision: Revision::new(2),
        change: added,
    });
    hq.handle(Input::Journal(change), morning());
    hq.handle(Input::Command(press), morning());

    assert_eq!(hq.key("g", morning()), Pressed::Waits);
    let Pressed::Runs(goes) = hq.key("s", morning()) else {
        panic!("it goes to the workspace");
    };
    hq.handle(Input::Command(goes), morning());

    let view = hq.view();
    assert_eq!(view.front, Screen::Workspace);
    let open = view.tabs.open.map(|it| it.name.clone());
    assert_eq!(open.as_deref(), Some("fail-fetch"));
    assert_eq!(view.keys_in, Area::List);
    let says: Vec<_> = view
        .toasts
        .iter()
        .map(|it| it.toast.title.as_str())
        .collect();
    assert_eq!(says, ["The session is gone"]);
}

#[test]
fn an_entry_of_the_journal_leads_to_the_session_that_sent_it_and_to_its_changes() {
    let goes = |key: &str, is_it: fn(&komrade_journal_client::Kind) -> bool| {
        let mut hq = at_the_journal();
        let entries = hq.view().journal.entries.clone().expect("the fixtures");
        let entry = entries.iter().find(|it| is_it(&it.kind)).expect("one");
        let press = Command::Journal(JournalCommand::Press(entry.number));
        hq.handle(Input::Command(press), morning());
        assert_eq!(hq.key("g", morning()), Pressed::Waits);
        let Pressed::Runs(goes) = hq.key(key, morning()) else {
            panic!("it goes there");
        };
        hq.handle(Input::Command(goes), morning());
        assert_eq!(hq.view().front, Screen::Workspace);
        hq.view().tabs.front().cloned()
    };
    let sender = goes(
        "s",
        |kind| matches!(kind, komrade_journal_client::Kind::MessageSent { to, .. } if to.to_string() == "claude@platform/backup-resume"),
    );
    assert!(matches!(sender, Some(Tab::Session(_))), "{sender:?}");
    let changes = goes("c", |kind| {
        matches!(kind, komrade_journal_client::Kind::ChangeMoved { .. })
    });
    assert_eq!(changes, Some(Tab::Changes));
}
