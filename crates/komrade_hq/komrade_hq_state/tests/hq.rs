//! The window as state, driven as the shell drives it: inputs in, the view and the effects out.

use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_state::{
    BranchView, ChecksMark, ChecksView, Command, Connection, Effect, Empty, Filter, Focus, Guide,
    Hq, InboxMessage, Input, Refusal, RowIcon, StackView, View, fixtures,
};
use komrade_kernel::SessionId;
use komrade_review_api::{
    Attachment, Checks, Concern, Group, Inbox, InboxChange, PullRequest, Refresh, Row, Source,
    SourceStatus, Timestamp,
};

const WIDGETS: &str = "github.com/acme/widgets";
const WIDGETS_GROUP: &str = "project:acme/widgets";
const GADGETS_GROUP: &str = "project:acme/gadgets";

const FIRST_REVISION: u64 = 1;
const SECOND_REVISION: u64 = 2;
const THIRD_REVISION: u64 = 3;

fn run() -> RunId {
    RunId::from_random_bits(1)
}

fn another_run() -> RunId {
    RunId::from_random_bits(2)
}

fn morning() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn noon() -> Timestamp {
    "2026-01-01T12:00:00Z".parse().unwrap()
}

/// A row with a name and a title, and nothing else.
fn row(id: &str) -> Row {
    Row {
        id: id.to_owned(),
        title: id.to_owned(),
        badges: Vec::new(),
        attachments: Vec::new(),
        children: Vec::new(),
    }
}

fn branch(branch: &str, base: Option<&str>) -> Attachment {
    Attachment::Branch {
        repository: WIDGETS.parse().unwrap(),
        branch: branch.to_owned(),
        base: base.map(str::to_owned),
    }
}

/// An open pull request of `author` with no check, which they opened.
fn pull_request(number: u64, title: &str, author: &str) -> PullRequest {
    PullRequest {
        number,
        title: title.to_owned(),
        author: author.to_owned(),
        draft: false,
        head_commit: "0".repeat(40),
        checks: Checks::default(),
        updated_at: morning(),
        url: format!("https://{WIDGETS}/pull/{number}"),
        concern: None,
    }
}

fn group(id: &str, title: &str, rows: Vec<Row>) -> Group {
    Group {
        id: id.to_owned(),
        title: Some(title.to_owned()),
        rows,
    }
}

fn snapshot_of(run: RunId, revision: u64, groups: Vec<Group>) -> Snapshot<Inbox> {
    Snapshot {
        run,
        revision: Revision::new(revision),
        state: Inbox {
            sources: Vec::new(),
            groups,
        },
    }
}

fn snapshot(groups: Vec<Group>) -> InboxMessage {
    StreamMessage::Snapshot(snapshot_of(run(), FIRST_REVISION, groups))
}

fn group_changed(revision: u64, group: Group) -> InboxMessage {
    StreamMessage::Change(Change {
        revision: Revision::new(revision),
        change: InboxChange::GroupChanged(group),
    })
}

/// A window that holds `groups`, as the first snapshot of a stream brought them.
fn holding(groups: Vec<Group>) -> Hq {
    let mut hq = Hq::new();
    hq.handle(Input::Review(snapshot(groups)), morning());
    hq
}

fn command(hq: &mut Hq, command: Command) {
    let effects = hq.handle(Input::Command(command), morning());
    assert_eq!(
        effects,
        [],
        "a command of the list asks nothing of the shell"
    );
}

/// The titles of the listed rows, in the order they are drawn.
fn listed(view: &View) -> Vec<&str> {
    view.inbox
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| row.title.as_str())
        .collect()
}

fn selected(view: &View) -> Option<&str> {
    view.inbox
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.selected)
        .map(|row| row.id.as_str())
}

#[test]
fn a_window_that_opens_follows_review_and_holds_nothing_yet() {
    let mut hq = Hq::new();

    let effects = hq.handle(Input::WindowOpened, morning());

    assert_eq!(effects, [Effect::Follow]);
    let view = hq.view();
    assert_eq!(view.connection, Connection::Connecting);
    assert_eq!(view.as_of, None);
    assert_eq!(view.inbox.empty, Some(Empty::NoRows));
    assert_eq!(view.strip, None);
    assert_eq!(view.crumbs, ["Inbox"]);
}

#[test]
fn a_snapshot_makes_the_window_live_and_selects_its_first_row() {
    let hq = holding(vec![
        group(GADGETS_GROUP, "acme/gadgets", vec![row("one")]),
        group(WIDGETS_GROUP, "acme/widgets", vec![row("two")]),
    ]);

    let view = hq.view();
    assert_eq!(view.connection, Connection::Live);
    assert_eq!(view.as_of, Some(morning()));
    assert_eq!(listed(&view), ["one", "two"]);
    assert_eq!(selected(&view), Some("one"));
    assert_eq!(view.crumbs, ["Inbox", "acme/gadgets", "one"]);
    assert_eq!(view.inbox.empty, None);
}

#[test]
fn the_rows_under_a_row_are_drawn_as_a_tree() {
    let stack = Row {
        children: vec![
            Row {
                children: vec![row("under the first")],
                ..row("first")
            },
            Row {
                children: vec![row("under the last")],
                ..row("last")
            },
        ],
        ..row("item")
    };
    let hq = holding(vec![group(WIDGETS_GROUP, "acme/widgets", vec![stack])]);

    let view = hq.view();
    let guides: Vec<(&str, &[Guide])> = view.inbox.groups[0]
        .rows
        .iter()
        .map(|row| (row.title.as_str(), row.guides.as_slice()))
        .collect();
    assert_eq!(
        guides,
        [
            ("item", [].as_slice()),
            ("first", &[Guide::Branch]),
            ("under the first", &[Guide::Pass, Guide::LastBranch]),
            ("last", &[Guide::LastBranch]),
            ("under the last", &[Guide::Blank, Guide::LastBranch]),
        ]
    );
}

#[test]
fn next_and_previous_move_through_every_listed_row_and_stop_at_the_ends() {
    let item = Row {
        children: vec![row("under")],
        ..row("item")
    };
    let mut hq = holding(vec![
        group(GADGETS_GROUP, "acme/gadgets", vec![item]),
        group(WIDGETS_GROUP, "acme/widgets", vec![row("other")]),
    ]);

    command(&mut hq, Command::PreviousRow);
    assert_eq!(
        selected(&hq.view()),
        Some("item"),
        "it stops at the first row"
    );

    command(&mut hq, Command::NextRow);
    assert_eq!(selected(&hq.view()), Some("under"));
    command(&mut hq, Command::NextRow);
    assert_eq!(selected(&hq.view()), Some("other"));
    command(&mut hq, Command::NextRow);
    assert_eq!(
        selected(&hq.view()),
        Some("other"),
        "it stops at the last row"
    );

    command(&mut hq, Command::PreviousRow);
    assert_eq!(selected(&hq.view()), Some("under"));
}

#[test]
fn a_click_selects_a_listed_row_and_no_other() {
    let mut hq = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("one"), row("two")],
    )]);

    command(
        &mut hq,
        Command::SelectRow {
            row: "two".to_owned(),
        },
    );
    assert_eq!(selected(&hq.view()), Some("two"));

    command(
        &mut hq,
        Command::SelectRow {
            row: "gone".to_owned(),
        },
    );
    assert_eq!(selected(&hq.view()), Some("two"));
}

#[test]
fn the_selection_stays_on_its_row_when_rows_come_before_it() {
    let mut hq = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("one"), row("two")],
    )]);
    command(&mut hq, Command::NextRow);

    hq.handle(
        Input::Review(group_changed(
            SECOND_REVISION,
            group(
                WIDGETS_GROUP,
                "acme/widgets",
                vec![row("new"), row("one"), row("two")],
            ),
        )),
        noon(),
    );

    let view = hq.view();
    assert_eq!(listed(&view), ["new", "one", "two"]);
    assert_eq!(selected(&view), Some("two"));
    assert_eq!(view.as_of, Some(noon()));
}

#[test]
fn the_selection_goes_to_the_row_that_took_the_place_of_one_that_left() {
    let mut hq = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("one"), row("two"), row("three")],
    )]);
    command(&mut hq, Command::NextRow);

    hq.handle(
        Input::Review(group_changed(
            SECOND_REVISION,
            group(
                WIDGETS_GROUP,
                "acme/widgets",
                vec![row("one"), row("three")],
            ),
        )),
        noon(),
    );

    assert_eq!(selected(&hq.view()), Some("three"));
}

#[test]
fn the_selection_goes_to_the_last_row_when_the_last_one_left_and_to_nothing_when_all_did() {
    let mut hq = holding(vec![
        group(GADGETS_GROUP, "acme/gadgets", vec![row("one")]),
        group(WIDGETS_GROUP, "acme/widgets", vec![row("two")]),
    ]);
    command(&mut hq, Command::NextRow);

    let removed = |revision: u64, group: &str| {
        StreamMessage::Change(Change {
            revision: Revision::new(revision),
            change: InboxChange::GroupRemoved {
                group: group.to_owned(),
            },
        })
    };
    hq.handle(
        Input::Review(removed(SECOND_REVISION, WIDGETS_GROUP)),
        noon(),
    );
    assert_eq!(selected(&hq.view()), Some("one"));

    hq.handle(
        Input::Review(removed(THIRD_REVISION, GADGETS_GROUP)),
        noon(),
    );
    let view = hq.view();
    assert_eq!(selected(&view), None);
    assert_eq!(view.strip, None);
    assert_eq!(view.inbox.empty, Some(Empty::NoRows));
}

#[test]
fn the_selection_survives_a_resync_and_the_snapshot_of_another_run() {
    let groups = || {
        vec![group(
            WIDGETS_GROUP,
            "acme/widgets",
            vec![row("one"), row("two")],
        )]
    };
    let mut hq = holding(groups());
    command(&mut hq, Command::NextRow);

    hq.handle(
        Input::Review(StreamMessage::Resync(snapshot_of(
            run(),
            SECOND_REVISION,
            groups(),
        ))),
        noon(),
    );
    assert_eq!(selected(&hq.view()), Some("two"));

    hq.handle(
        Input::Review(StreamMessage::Snapshot(snapshot_of(
            another_run(),
            FIRST_REVISION,
            groups(),
        ))),
        noon(),
    );
    assert_eq!(selected(&hq.view()), Some("two"));
}

#[test]
fn a_change_that_is_not_later_than_what_the_window_holds_is_left_out() {
    let mut hq = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("held")],
    )]);

    hq.handle(
        Input::Review(group_changed(
            FIRST_REVISION,
            group(WIDGETS_GROUP, "acme/widgets", vec![row("older")]),
        )),
        noon(),
    );
    assert_eq!(listed(&hq.view()), ["held"]);

    hq.handle(
        Input::Review(group_changed(
            SECOND_REVISION,
            group(WIDGETS_GROUP, "acme/widgets", vec![row("newer")]),
        )),
        noon(),
    );
    assert_eq!(listed(&hq.view()), ["newer"]);
}

#[test]
fn a_change_of_another_run_counts_from_the_snapshot_of_that_run() {
    let mut hq = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("held")],
    )]);
    hq.handle(
        Input::Review(group_changed(
            THIRD_REVISION,
            group(
                WIDGETS_GROUP,
                "acme/widgets",
                vec![row("late in the first run")],
            ),
        )),
        morning(),
    );

    hq.handle(
        Input::Review(StreamMessage::Snapshot(snapshot_of(
            another_run(),
            FIRST_REVISION,
            vec![group(
                WIDGETS_GROUP,
                "acme/widgets",
                vec![row("the other run")],
            )],
        ))),
        noon(),
    );
    hq.handle(
        Input::Review(group_changed(
            SECOND_REVISION,
            group(WIDGETS_GROUP, "acme/widgets", vec![row("its first change")]),
        )),
        noon(),
    );

    assert_eq!(listed(&hq.view()), ["its first change"]);
}

#[test]
fn a_change_before_any_snapshot_is_left_out() {
    let mut hq = Hq::new();

    hq.handle(
        Input::Review(group_changed(
            FIRST_REVISION,
            group(WIDGETS_GROUP, "acme/widgets", vec![row("early")]),
        )),
        morning(),
    );

    assert_eq!(listed(&hq.view()), [] as [&str; 0]);
}

#[test]
fn a_stream_that_does_not_open_says_why_and_keeps_what_the_window_held() {
    let mut hq = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("held")],
    )]);

    let ended = hq.handle(Input::StreamEnded, noon());
    assert_eq!(ended, [Effect::Follow]);
    assert_eq!(hq.view().connection, Connection::Connecting);

    let refused = hq.handle(Input::StreamRefused(Refusal::Unreachable), noon());
    assert_eq!(refused, [], "the shell tries again by itself");
    assert_eq!(hq.view().connection, Connection::NoDaemon);

    hq.handle(Input::StreamRefused(Refusal::NotServed), noon());
    let view = hq.view();
    assert_eq!(view.connection, Connection::NotServed);
    assert_eq!(listed(&view), ["held"]);
    assert_eq!(
        view.as_of,
        Some(morning()),
        "it is as old as the last message"
    );
}

#[test]
fn a_stream_that_opens_again_starts_with_a_snapshot_and_the_selection_stays() {
    let groups = || {
        vec![group(
            WIDGETS_GROUP,
            "acme/widgets",
            vec![row("one"), row("two")],
        )]
    };
    let mut hq = holding(groups());
    command(&mut hq, Command::NextRow);
    hq.handle(Input::StreamEnded, noon());
    hq.handle(Input::StreamRefused(Refusal::Unreachable), noon());

    hq.handle(
        Input::Review(StreamMessage::Snapshot(snapshot_of(
            another_run(),
            FIRST_REVISION,
            groups(),
        ))),
        noon(),
    );

    let view = hq.view();
    assert_eq!(view.connection, Connection::Live);
    assert_eq!(selected(&view), Some("two"));
}

#[test]
fn a_window_that_comes_to_the_front_refreshes_while_it_is_live_and_not_before() {
    let mut hq = Hq::new();
    assert_eq!(hq.handle(Input::WindowActivated, morning()), []);

    hq.handle(Input::Review(snapshot(Vec::new())), morning());
    assert_eq!(
        hq.handle(Input::WindowActivated, morning()),
        [Effect::Send(Refresh::default())]
    );

    hq.handle(Input::StreamEnded, morning());
    assert_eq!(hq.handle(Input::WindowActivated, morning()), []);
}

/// Two items: a worktree called `login` on `feat/login` with the pull request 12 of `robin`, and one row under
/// it; and a worktree called `scratch` with nothing else.
fn login_and_scratch() -> Vec<Group> {
    let login = Row {
        attachments: vec![
            branch("feat/login", Some("main")),
            Attachment::PullRequest(pull_request(12, "Add the form", "robin")),
        ],
        children: vec![row("stacked on login")],
        ..row("login")
    };
    vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![login, row("scratch")],
    )]
}

#[test]
fn a_search_keeps_the_items_that_have_every_word_in_any_order() {
    let mut hq = holding(login_and_scratch());
    let mut searched = |query: &str| {
        command(
            &mut hq,
            Command::Search {
                query: query.to_owned(),
            },
        );
        hq.view()
            .inbox
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .map(|row| row.title.clone())
            .collect::<Vec<_>>()
    };

    let the_stack = ["login", "stacked on login"];
    assert_eq!(
        searched("form add"),
        the_stack,
        "the title of its pull request"
    );
    assert_eq!(searched("#12"), the_stack, "its number");
    assert_eq!(searched("ROBIN"), the_stack, "its author, in any case");
    assert_eq!(searched("feat/login"), the_stack, "its branch");
    assert_eq!(
        searched("stacked"),
        the_stack,
        "a row under it keeps the stack whole"
    );
    assert_eq!(searched("scratch"), ["scratch"]);
    assert_eq!(
        searched("widgets"),
        ["login", "stacked on login", "scratch"],
        "the title of the group"
    );
    assert_eq!(searched("widgets scratch"), ["scratch"]);
    assert_eq!(searched("   "), ["login", "stacked on login", "scratch"]);
}

#[test]
fn a_search_that_keeps_nothing_says_so_and_closing_it_lists_everything_again() {
    let mut hq = holding(login_and_scratch());

    command(&mut hq, Command::OpenSearch);
    command(
        &mut hq,
        Command::Search {
            query: "nowhere".to_owned(),
        },
    );
    let view = hq.view();
    assert_eq!(view.inbox.empty, Some(Empty::NoneKept));
    assert_eq!(view.strip, None);
    assert_eq!(view.inbox.all, 3, "the inbox still has its rows");

    command(&mut hq, Command::CloseSearch);
    let view = hq.view();
    assert_eq!(view.inbox.search, None);
    assert_eq!(listed(&view), ["login", "stacked on login", "scratch"]);
    assert_eq!(selected(&view), Some("login"));
}

#[test]
fn the_selection_follows_the_search_and_stays_when_the_search_ends() {
    let mut hq = holding(login_and_scratch());

    command(
        &mut hq,
        Command::Search {
            query: "scratch".to_owned(),
        },
    );
    assert_eq!(selected(&hq.view()), Some("scratch"));

    command(&mut hq, Command::CloseSearch);
    assert_eq!(selected(&hq.view()), Some("scratch"));
}

#[test]
fn the_keys_are_text_while_they_are_in_the_search_field() {
    let mut hq = holding(login_and_scratch());
    assert_eq!(hq.focus(), Focus::Inbox);
    assert_eq!(hq.command_for("j"), Some(Command::NextRow));
    assert_eq!(hq.command_for("k"), Some(Command::PreviousRow));
    assert_eq!(hq.command_for("/"), Some(Command::OpenSearch));

    command(&mut hq, Command::OpenSearch);
    assert_eq!(hq.focus(), Focus::Search);
    assert_eq!(hq.command_for("j"), None);
    assert_eq!(hq.command_for("enter"), Some(Command::KeepSearch));
    assert_eq!(hq.command_for("escape"), Some(Command::CloseSearch));
}

#[test]
fn keeping_a_search_puts_the_keys_back_in_the_list_and_keeps_what_it_lists() {
    let mut hq = holding(login_and_scratch());
    command(&mut hq, Command::OpenSearch);
    command(
        &mut hq,
        Command::Search {
            query: "scratch".to_owned(),
        },
    );

    command(&mut hq, Command::KeepSearch);

    assert_eq!(hq.focus(), Focus::Inbox);
    let view = hq.view();
    assert_eq!(listed(&view), ["scratch"]);
    let search = view.inbox.search.expect("the search is held");
    assert_eq!((search.query.as_str(), search.focused), ("scratch", false));
    assert_eq!(hq.command_for("escape"), Some(Command::CloseSearch));

    command(&mut hq, Command::OpenSearch);
    assert_eq!(hq.focus(), Focus::Search);
    assert_eq!(
        listed(&hq.view()),
        ["scratch"],
        "opening it again keeps its words"
    );
}

#[test]
fn keeping_a_search_with_no_word_ends_it() {
    let mut hq = holding(login_and_scratch());
    command(&mut hq, Command::OpenSearch);

    command(&mut hq, Command::KeepSearch);

    assert_eq!(hq.view().inbox.search, None);
    assert_eq!(hq.focus(), Focus::Inbox);
}

#[test]
fn the_filter_of_pull_requests_keeps_an_item_with_one_on_any_of_its_rows() {
    let under = Row {
        attachments: vec![Attachment::PullRequest(pull_request(7, "Below", "robin"))],
        ..row("has one")
    };
    let item = Row {
        children: vec![under],
        ..row("has one under it")
    };
    let mut hq = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("has none"), item],
    )]);
    let view = hq.view();
    assert_eq!((view.inbox.all, view.inbox.with_pull_request), (3, 1));
    assert_eq!(view.inbox.filter, Filter::All);

    command(
        &mut hq,
        Command::Show {
            filter: Filter::PullRequests,
        },
    );

    let view = hq.view();
    assert_eq!(listed(&view), ["has one under it", "has one"]);
    assert_eq!(selected(&view), Some("has one under it"));
    assert_eq!((view.inbox.all, view.inbox.with_pull_request), (3, 1));

    command(
        &mut hq,
        Command::Show {
            filter: Filter::All,
        },
    );
    assert_eq!(
        listed(&hq.view()),
        ["has none", "has one under it", "has one"]
    );
}

#[test]
fn a_row_shows_what_it_has_attached_and_nothing_it_lacks() {
    let session = SessionId::from("a1b2c3d4");
    let checks = |passed, failed, running| Checks {
        passed,
        failed,
        running,
    };
    let with = |id: &str, attachments: Vec<Attachment>| Row {
        attachments,
        ..row(id)
    };
    let draft = PullRequest {
        draft: true,
        checks: checks(1, 0, 1),
        ..pull_request(3, "A draft", "robin")
    };
    let failing = PullRequest {
        checks: checks(1, 1, 1),
        ..pull_request(4, "failing", "robin")
    };
    let passed = PullRequest {
        checks: checks(2, 0, 0),
        ..pull_request(5, "Passed", "robin")
    };
    let hq = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![
            row("plain"),
            with(
                "worktree",
                vec![Attachment::Worktree {
                    path: "/work/one".to_owned(),
                }],
            ),
            with("branch", vec![branch("feat/one", None)]),
            with(
                "session",
                vec![
                    Attachment::Session {
                        id: session.clone(),
                    },
                    branch("feat/two", None),
                ],
            ),
            with("draft", vec![Attachment::PullRequest(draft)]),
            with("failing", vec![Attachment::PullRequest(failing)]),
            with(
                "passed",
                vec![
                    Attachment::Session {
                        id: session.clone(),
                    },
                    Attachment::PullRequest(passed),
                ],
            ),
            with("unknown", vec![Attachment::Unknown]),
        ],
    )]);

    let view = hq.view();
    let shown: Vec<_> = view.inbox.groups[0]
        .rows
        .iter()
        .map(|row| {
            (
                row.title.as_str(),
                row.icon,
                row.number,
                row.detail.as_deref(),
                row.session.as_ref(),
                row.checks,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("plain", RowIcon::Plain, None, None, None, None),
            ("worktree", RowIcon::Worktree, None, None, None, None),
            ("branch", RowIcon::Branch, None, None, None, None),
            (
                "session",
                RowIcon::Session,
                None,
                None,
                Some(&session),
                None
            ),
            (
                "draft",
                RowIcon::Draft,
                Some(3),
                Some("A draft"),
                None,
                Some(ChecksMark::Running)
            ),
            (
                "failing",
                RowIcon::PullRequest,
                Some(4),
                None,
                None,
                Some(ChecksMark::Failed)
            ),
            (
                "passed",
                RowIcon::PullRequest,
                Some(5),
                Some("Passed"),
                Some(&session),
                Some(ChecksMark::Passed)
            ),
            ("unknown", RowIcon::Plain, None, None, None, None),
        ]
    );
}

#[test]
fn the_strip_says_everything_about_the_selected_row_on_one_line() {
    let session = SessionId::from("a1b2c3d4");
    let asked = PullRequest {
        draft: true,
        checks: Checks {
            passed: 3,
            failed: 0,
            running: 1,
        },
        concern: Some(Concern::AsksMyReview),
        ..pull_request(12, "Add the form", "robin")
    };
    let login = Row {
        badges: vec!["new".to_owned()],
        attachments: vec![
            Attachment::Worktree {
                path: "/work/widgets/login".to_owned(),
            },
            Attachment::Session {
                id: session.clone(),
            },
            branch("feat/login", Some("feat/auth")),
            Attachment::PullRequest(asked),
            Attachment::Stack {
                position: 2,
                size: 3,
                id: None,
            },
        ],
        ..row("login")
    };
    let mut hq = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![login, row("scratch")],
    )]);

    let view = hq.view();
    assert_eq!(view.crumbs, ["Inbox", "acme/widgets", "#12"]);
    let strip = view.strip.expect("a row is selected");
    assert_eq!(strip.icon, RowIcon::Draft);
    assert_eq!(strip.number, Some(12));
    assert_eq!(strip.title, "Add the form");
    assert_eq!(
        strip.checks,
        Some(ChecksView {
            mark: ChecksMark::Running,
            passed: 3,
            total: 4,
        })
    );
    assert!(strip.draft);
    assert_eq!(strip.concern, Some(Concern::AsksMyReview));
    assert_eq!(strip.author.as_deref(), Some("robin"));
    assert_eq!(
        strip.branch,
        Some(BranchView {
            branch: "feat/login".to_owned(),
            base: Some("feat/auth".to_owned()),
        })
    );
    assert_eq!(
        strip.stack,
        Some(StackView {
            position: 2,
            size: 3,
        })
    );
    assert_eq!(strip.session, Some(session));
    assert_eq!(strip.worktree.as_deref(), Some("/work/widgets/login"));
    assert_eq!(strip.badges, ["new"]);

    command(&mut hq, Command::NextRow);
    let strip = hq.view().strip.expect("a row is selected");
    assert_eq!(strip.title, "scratch");
    assert_eq!(
        (
            strip.number,
            strip.checks,
            strip.draft,
            strip.concern,
            strip.author,
            strip.branch
        ),
        (None, None, false, None, None, None)
    );
    assert_eq!(
        (strip.stack, strip.session, strip.worktree, strip.badges),
        (None, None, None, Vec::new())
    );
}

#[test]
fn the_sources_of_the_inbox_are_shown_as_review_states_them() {
    let sessions = Source {
        id: "sessions".to_owned(),
        title: "Sessions".to_owned(),
        status: SourceStatus::Current { at: morning() },
    };
    let forge = Source {
        id: "forge.example".to_owned(),
        title: "A forge".to_owned(),
        status: SourceStatus::Waiting,
    };
    let mut hq = holding(Vec::new());

    hq.handle(
        Input::Review(StreamMessage::Change(Change {
            revision: Revision::new(SECOND_REVISION),
            change: InboxChange::SourcesChanged {
                sources: vec![sessions.clone(), forge.clone()],
            },
        })),
        noon(),
    );

    let view = hq.view();
    assert_eq!(view.inbox.sources, [sessions, forge]);
    assert_eq!(view.inbox.empty, Some(Empty::NoRows));
}

#[test]
fn the_hints_name_the_keys_that_work_where_the_keys_are() {
    let caps = |hq: &Hq| -> Vec<&'static str> {
        hq.view()
            .hints
            .iter()
            .flat_map(|hint| hint.keys.iter().copied())
            .collect()
    };
    let mut hq = holding(login_and_scratch());
    assert_eq!(caps(&hq), ["J", "K", "/"]);

    command(&mut hq, Command::OpenSearch);
    assert_eq!(caps(&hq), ["↵", "esc"]);

    command(
        &mut hq,
        Command::Search {
            query: "scratch".to_owned(),
        },
    );
    command(&mut hq, Command::KeepSearch);
    assert_eq!(caps(&hq), ["J", "K", "/", "esc"]);
}

#[test]
fn the_fixtures_are_an_inbox_as_review_states_one() {
    let inbox = fixtures::inbox();

    let groups: Vec<&str> = inbox.groups.iter().map(|group| group.id.as_str()).collect();
    let mut sorted = groups.clone();
    sorted.sort_unstable();
    assert_eq!(groups, sorted, "review lists its groups by their name");

    let mut hq = Hq::new();
    hq.handle(Input::Review(fixtures::snapshot()), fixtures::as_of());
    let view = hq.view();
    let mut names: Vec<&str> = view
        .inbox
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(names.len(), view.inbox.all);
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), view.inbox.all, "no two rows have one name");
}
