//! The list as state, driven as the app drives it: inputs in, the view and the events out.

use std::collections::BTreeMap;

use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_inbox::{
    AdditionOutcome, AdoptionOutcome, Answer, Asked, COMMANDS, Came, ChangedIn, ChecksMark,
    DisplayOptions, Dot, Empty, EndOutcome, FIELD_KEYS, Filter, Folding, Hangs, HeadingId,
    HeadingView, InboxCommand, InboxEvent, InboxInput, InboxMessage, InboxState, InboxView,
    LEFT_OUT, LeftOut, LineView, QuestionCommand, QuestionView, RowIcon, SearchView, SelectedRow,
    SessionOfThen, SessionsMessage, Show, Sign, TerminalView, TileKind, TileView, Tone, Toward,
    WorkspaceEnd, fixtures, words,
};
use komrade_hq_shell::{
    ChangeRef, Failure, Focus, Mark, Offer, OpenWorkspace, Page, RESTS_AFTER, RowId, SelectedBy,
    SessionName, ShownWorktree, StartedBy, Symbol, Then, Toast, ToastButton, ToastTone,
    UnreadCounts, Within, WorkspaceKind, WorkspaceLayout, bound_to, command_for,
};
use komrade_kernel::SessionId;
use komrade_review_api::{
    Adoption, Attachment, Checks, ForgeError, Group, Inbox, InboxChange, Looked, PullRequest,
    ReadState, Row, Source, SourceKind, SourceStatus, Timestamp,
};
use komrade_sessions_api::{
    Agent, AgentCli, AgentState, BlockedOn, Place, Session, SessionList, SessionListChange,
    TerminalState,
};
use komrade_workspaces_api::{
    Consent, LeftBehind, NestedRepository, NestedWork, SessionThere, ToGiveUp, Unknown, WorkToLose,
};

const WIDGETS: &str = "github.com/acme/widgets";
const WIDGETS_GROUP: &str = "repository:example.com/acme/widgets";
const GADGETS_GROUP: &str = "repository:example.com/acme/gadgets";

/// The rows of [`login_and_scratch`], by their names, which are their titles too.
const LOGIN: &str = "login";
const STACKED_ON_LOGIN: &str = "stacked on login";
const SCRATCH: &str = "scratch";

/// The number of the pull request on the branch of [`LOGIN`].
const LOGIN_PULL_REQUEST: u64 = 12;

/// How many commits an unread row has past my read mark.
const NEW_COMMITS: u32 = 2;

const FIRST_REVISION: u64 = 1;
const SECOND_REVISION: u64 = 2;
const THIRD_REVISION: u64 = 3;
const FOURTH_REVISION: u64 = 4;

fn run() -> RunId {
    RunId::from_random_bits(1)
}

fn another_run() -> RunId {
    RunId::from_random_bits(2)
}

fn morning() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

/// A row with a name and a title, and nothing else.
fn row(id: &str) -> Row {
    Row {
        id: id.to_owned(),
        title: id.to_owned(),
        full_title: None,
        folders: Vec::new(),
        state: None,
        answered: 0,
        last_verdict: None,
        adoption: None,
        can_join: Vec::new(),
        badges: Vec::new(),
        attachments: Vec::new(),
        children: Vec::new(),
        changed_at: None,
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
        code: None,
        title: title.to_owned(),
        author: author.to_owned(),
        draft: false,
        head_commit: "0".repeat(40),
        checks: Some(Checks::default()),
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

/// An inbox that holds nothing yet, and lists every item.
fn listing_all() -> InboxState {
    InboxState::new()
}

/// An inbox that holds `groups`, as the first snapshot of a stream brought them.
fn holding(groups: Vec<Group>) -> InboxState {
    let mut inbox = listing_all();
    inbox.handle(InboxInput::Review(snapshot(groups)), morning());
    inbox
}

fn command(inbox: &mut InboxState, command: InboxCommand) -> Vec<InboxEvent> {
    inbox.handle(InboxInput::Command(command), morning())
}

/// What the rest of the app hears of a selected row that names no branch.
fn selected_row(row: &str, by: SelectedBy) -> InboxEvent {
    InboxEvent::Selected(Some(SelectedRow {
        row: RowId::new(row),
        tile: RowId::new(row),
        changes: Vec::new(),
        change: None,
        layout: WorkspaceLayout::IsWorktree,
        worktrees: Vec::new(),
        codes: BTreeMap::new(),
        without_pull_request: Vec::new(),
        by,
    }))
}

/// What names the change of `branch` in the repository that every branch of these tests is in.
fn change_ref(branch: &str) -> ChangeRef {
    ChangeRef {
        repository: WIDGETS.parse().unwrap(),
        branch: branch.to_owned(),
    }
}

/// The titles of the listed rows, in the order they are drawn.
fn listed(view: &InboxView) -> Vec<&str> {
    view.groups
        .iter()
        .flat_map(|group| group.tiles())
        .map(|row| row.title.as_str())
        .collect()
}

fn tiles(view: &InboxView) -> impl Iterator<Item = &TileView> {
    view.groups.iter().flat_map(|group| group.tiles())
}

fn selected(view: &InboxView) -> Option<&str> {
    view.groups
        .iter()
        .flat_map(|group| group.tiles())
        .find(|row| row.selected)
        .map(|row| row.id.as_str())
}

/// What the button of `toast` copies.
fn copies(toast: Toast) -> Option<String> {
    match toast.button? {
        ToastButton::Copies(button) => Some(button.copies),
        ToastButton::Shows { .. } => None,
    }
}

#[test]
fn an_inbox_that_heard_nothing_yet_has_no_row_and_no_selection() {
    let inbox = listing_all();

    let view = inbox.view();
    assert_eq!(view.empty, Some(Empty::NoRows));
    assert_eq!(selected(view), None);
}

#[test]
fn a_first_project_says_what_comes_next_until_a_worktree_in_it_is_adopted() {
    let project = |rows| vec![group(PROJECT_GROUP, "platform", rows)];
    let empty = |rows| holding(project(rows)).view().empty;
    let left = || not_adopted("notes", "notes", READ);

    assert_eq!(empty(vec![]), None, "its heading is there, with its \"+\"");
    assert_eq!(empty(vec![left()]), Some(Empty::NoneAdopted));
    assert_eq!(empty(vec![left(), row("one")]), None);

    let mut nothing_needs_me = holding(project(vec![left()]));
    let filter = Filter::Inbox;
    command(&mut nothing_needs_me, InboxCommand::Show { filter });
    assert_eq!(nothing_needs_me.view().empty, Some(Empty::NothingNeedsMe));

    let mut no_row = holding(project(vec![]));
    command(&mut no_row, InboxCommand::Show { filter });
    assert_eq!(no_row.view().empty, Some(Empty::NoRows));
}

/// A row that is there for its pull request alone.
fn only_a_pull_request(number: u64) -> Row {
    Row {
        attachments: vec![Attachment::PullRequest(pull_request(
            number, "orders", "sam",
        ))],
        changed_at: Some(morning() - chrono::TimeDelta::days(3)),
        ..row("orders")
    }
}

/// An inbox with these groups, whose rows are as of now, from a daemon that looked so far.
fn known(groups: Vec<Group>, looked: Looked) -> InboxState {
    told(InboxState::new(), groups, looked)
}

fn told(mut inbox: InboxState, groups: Vec<Group>, looked: Looked) -> InboxState {
    inbox.handle(InboxInput::Review(snapshot(groups)), morning());
    let current = SourceStatus::Current { at: morning() };
    let workspaces = Source {
        kind: SourceKind::Rows { looked },
        ..source("workspaces", current)
    };
    inbox.handle(
        sources_changed(SECOND_REVISION, vec![workspaces]),
        morning(),
    );
    inbox
}

#[test]
fn without_a_project_the_list_says_so_also_over_the_pull_requests_of_a_repository() {
    let asked_of_me = || {
        let rows = vec![only_a_pull_request(7)];
        vec![group(WIDGETS_GROUP, "acme/widgets", rows)]
    };
    for groups in [vec![], asked_of_me()] {
        let listed_then = groups.len();
        let mut inbox = known(groups, Looked::Everywhere);
        for filter in [Filter::All, Filter::Inbox] {
            command(&mut inbox, InboxCommand::Show { filter });
            assert_eq!(inbox.view().empty, Some(Empty::NoProject), "{filter:?}");
        }
        let filter = Filter::All;
        command(&mut inbox, InboxCommand::Show { filter });
        assert_eq!(inbox.view().groups.len(), listed_then);
    }

    let mut short = InboxState::new();
    let changed_in = ChangedIn::LastDay;
    command(&mut short, InboxCommand::ChangeIn { changed_in });
    let mut too_old = told(short, asked_of_me(), Looked::WhereItCould);
    assert_eq!(too_old.view().groups, []);
    assert_eq!(too_old.view().empty, Some(Empty::NoProject));

    command(&mut too_old, InboxCommand::OpenSearch);
    let query = "nowhere".to_owned();
    command(&mut too_old, InboxCommand::Search { query });
    assert_eq!(too_old.view().empty, Some(Empty::NoneKept));
}

#[test]
fn that_there_is_no_project_is_said_only_once_the_daemon_knows_it() {
    let mut looks = known(vec![], Looked::NotEverywhere);
    for filter in [Filter::All, Filter::Inbox] {
        command(&mut looks, InboxCommand::Show { filter });
        assert_eq!(looks.view().empty, Some(Empty::LookingForProjects));
    }
    let rows = vec![only_a_pull_request(7)];
    let asked_of_me = vec![group(WIDGETS_GROUP, "acme/widgets", rows)];
    assert_eq!(known(asked_of_me, Looked::NotEverywhere).view().empty, None);

    let mut says_nothing = holding(vec![]);
    let waiting = vec![source("workspaces", SourceStatus::Waiting)];
    says_nothing.handle(sources_changed(SECOND_REVISION, waiting), morning());
    assert_eq!(says_nothing.view().empty, Some(Empty::NoRows));
}

#[test]
fn a_pull_request_without_a_workspace_does_not_hide_that_nothing_is_adopted() {
    let of = |rows| {
        let pull_requests = group(WIDGETS_GROUP, "acme/widgets", vec![only_a_pull_request(7)]);
        known(
            vec![group(PROJECT_GROUP, "platform", rows), pull_requests],
            Looked::Everywhere,
        )
    };
    let left = || not_adopted("notes", "notes", READ);
    let none_adopted = of(vec![left(), only_a_pull_request(8)]);
    assert_eq!(none_adopted.view().empty, Some(Empty::NoneAdopted));
    let adopted = of(vec![left(), row("one")]);
    assert_eq!(adopted.view().empty, None);
}

#[test]
fn a_snapshot_selects_its_first_row_and_says_so() {
    let mut inbox = listing_all();

    let events = inbox.handle(
        InboxInput::Review(snapshot(vec![
            group(GADGETS_GROUP, "acme/gadgets", vec![row("one")]),
            group(WIDGETS_GROUP, "acme/widgets", vec![row("two")]),
        ])),
        morning(),
    );

    assert_eq!(events, [selected_row("one", SelectedBy::Itself)]);
    let view = inbox.view();
    assert_eq!(listed(view), ["one", "two"]);
    assert_eq!(selected(view), Some("one"));
    assert_eq!(view.empty, None);
}

#[test]
fn the_tiles_under_a_tile_hang_one_step_in_however_deep_they_are() {
    let stack = Row {
        children: vec![
            Row {
                children: vec![row("under the first")],
                ..row("first")
            },
            row("last"),
        ],
        ..row("item")
    };
    let inbox = holding(vec![group(WIDGETS_GROUP, "acme/widgets", vec![stack])]);

    let hangs: Vec<(&str, Option<Hangs>)> = tiles(inbox.view())
        .map(|tile| (tile.title.as_str(), tile.hangs))
        .collect();
    assert_eq!(
        hangs,
        [
            ("item", None),
            ("first", Some(Hangs::Between)),
            ("under the first", Some(Hangs::Between)),
            ("last", Some(Hangs::Last)),
        ]
    );
}

/// The headings of the list.
fn headings(view: &InboxView) -> impl Iterator<Item = &HeadingView> {
    view.groups.iter().flat_map(|group| group.headings())
}

/// The heading that the keys are at.
fn at_heading(view: &InboxView) -> Option<String> {
    let heading = headings(view).find(|heading| heading.selected)?;
    Some(heading.path.join("/"))
}

/// How many workspaces are under each heading.
fn counts(view: &InboxView) -> Vec<usize> {
    headings(view).map(|heading| heading.count).collect()
}

/// The lines of the list as they are drawn: a heading by its path with `/` after it, and while it is collapsed `+`
/// with how many workspaces are under it, and `*` when one of them needs me; and a tile by its title, one step in when
/// it is under another.
fn drawn(view: &InboxView) -> Vec<String> {
    let line = |line: &LineView| match line {
        LineView::Heading(heading) => {
            let hidden = match heading.folding {
                Some(Folding::Expanded) | None => String::new(),
                Some(Folding::Collapsed) => {
                    let dot = heading.dot.map(|_| " *").unwrap_or_default();
                    format!(" +{}{dot}", heading.count)
                }
            };
            format!("{}/{hidden}", heading.path.join("/"))
        }
        LineView::Tile(tile) => match tile.hangs {
            Some(_) => format!("  {}", tile.title),
            None => tile.title.clone(),
        },
    };
    let lines = view.groups.iter().flat_map(|group| &group.lines);
    lines.map(line).collect()
}

fn in_folders(folders: &[&str], row: Row) -> Row {
    Row {
        folders: folders.iter().map(ToString::to_string).collect(),
        full_title: Some(format!("widgets/{}/{}", folders.join("/"), row.title)),
        ..row
    }
}

/// A group with an item in no folder, whose newest item is in the folder `0.19`, with a child from `0.20`, and with a
/// folder in a folder.
fn with_folders() -> InboxState {
    let login = Row {
        children: vec![Row {
            full_title: Some("widgets/0.20/spike".to_owned()),
            ..row("0.20/spike")
        }],
        ..aged("login", 1, UNREAD)
    };
    holding(vec![group(
        WIDGETS_GROUP,
        "widgets",
        vec![
            aged("docs", 2, READ),
            in_folders(&["0.19"], aged("main", 5, READ)),
            in_folders(&["releases", "0.18"], aged("fix", 3, UNREAD)),
            in_folders(&["0.19"], login),
            in_folders(&["releases"], aged("notes", 4, READ)),
        ],
    )])
}

/// The heading of these folders in the group of [`with_folders`].
fn heading(path: &[&str]) -> HeadingId {
    HeadingId {
        group: WIDGETS_GROUP.to_owned(),
        path: path.iter().map(ToString::to_string).collect(),
    }
}

fn toggle(path: &[&str]) -> InboxCommand {
    InboxCommand::ToggleHeading {
        heading: heading(path),
    }
}

#[test]
fn workspaces_directly_in_a_project_stand_under_its_name_first_and_each_folder_has_one_heading() {
    let mut inbox = with_folders();

    assert_eq!(
        drawn(inbox.view()),
        [
            "widgets/",
            "docs",
            "widgets/0.19/",
            "login",
            "  0.20/spike",
            "main",
            "widgets/releases/",
            "notes",
            "widgets/releases/0.18/",
            "fix",
        ]
    );
    assert_eq!(inbox.view().all, 5, "a heading is no item");
    assert_eq!(inbox.view().need_me, 2);
    let marks: Vec<Option<char>> = headings(inbox.view()).map(|it| it.mark).collect();
    assert_eq!(marks, [Some('W'), None, None, None]);

    command(&mut inbox, select("login"));
    let filter = Filter::Inbox;
    command(&mut inbox, InboxCommand::Show { filter });
    assert_eq!(
        drawn(inbox.view()),
        [
            "widgets/0.19/",
            "login",
            "  0.20/spike",
            "widgets/releases/0.18/",
            "fix"
        ],
        "each item is judged by itself, and a heading is there for what is listed under it"
    );
}

#[test]
fn a_heading_that_i_select_leaves_the_tile_selected_and_says_nothing() {
    let mut inbox = with_folders();
    command(&mut inbox, select("docs"));

    assert_eq!(command(&mut inbox, InboxCommand::NextRow), []);
    assert_eq!(at_heading(inbox.view()).as_deref(), Some("widgets/0.19"));
    assert_eq!(selected(inbox.view()), Some("docs"));

    let first = command(&mut inbox, InboxCommand::NextRow);
    assert_eq!(first, [selected_row("login", SelectedBy::Itself)]);
    assert_eq!(at_heading(inbox.view()), None);

    let releases = InboxCommand::SelectHeading {
        heading: heading(&["releases"]),
    };
    assert_eq!(command(&mut inbox, releases), [], "a click selects it too");
    assert_eq!(
        at_heading(inbox.view()).as_deref(),
        Some("widgets/releases")
    );
    assert_eq!(selected(inbox.view()), Some("login"));

    let nowhere = InboxCommand::SelectHeading {
        heading: heading(&["nowhere"]),
    };
    command(&mut inbox, nowhere);
    assert_eq!(
        at_heading(inbox.view()).as_deref(),
        Some("widgets/releases")
    );
}

#[test]
fn collapsing_the_heading_over_the_selected_tile_keeps_it_selected_and_takes_the_keys() {
    let mut inbox = with_folders();
    command(&mut inbox, select("main"));

    assert_eq!(command(&mut inbox, toggle(&["0.19"])), []);

    let view = inbox.view();
    assert_eq!(
        drawn(view),
        [
            "widgets/",
            "docs",
            "widgets/0.19/ +3 *",
            "widgets/releases/",
            "notes",
            "widgets/releases/0.18/",
            "fix",
        ],
        "it says how many workspaces it hides, and that one of them is unread"
    );
    assert_eq!(view.all, 5, "what is collapsed is still listed");
    assert_eq!(at_heading(view).as_deref(), Some("widgets/0.19"));
    let at = view.open.as_ref().map(RowId::as_str);
    assert_eq!(at, Some("main"), "its change stays shown");

    command(&mut inbox, InboxCommand::NextRow);
    let next = command(&mut inbox, InboxCommand::NextRow);
    assert_eq!(next, [selected_row("notes", SelectedBy::Itself)]);
}

#[test]
fn the_arrows_and_space_fold_the_heading_and_left_goes_from_a_tile_to_its_heading() {
    let key = |key: &str| command_for(COMMANDS, key, Focus::Commands).expect("a command");
    let mut inbox = with_folders();
    command(&mut inbox, select("main"));
    let folding = |inbox: &InboxState| {
        let mut headings = headings(inbox.view());
        headings.find(|it| it.selected).and_then(|it| it.folding)
    };

    command(&mut inbox, key("space"));
    command(&mut inbox, key("right"));
    assert_eq!(at_heading(inbox.view()), None, "a tile does not fold");

    command(&mut inbox, key("left"));
    assert_eq!(at_heading(inbox.view()).as_deref(), Some("widgets/0.19"));
    assert_eq!(folding(&inbox), Some(Folding::Expanded));
    command(&mut inbox, key("left"));
    assert_eq!(folding(&inbox), Some(Folding::Collapsed));
    command(&mut inbox, key("left"));
    assert_eq!(folding(&inbox), Some(Folding::Collapsed));
    command(&mut inbox, key("right"));
    assert_eq!(folding(&inbox), Some(Folding::Expanded));
    command(&mut inbox, key("space"));
    assert_eq!(folding(&inbox), Some(Folding::Collapsed));
    command(&mut inbox, key("enter"));
    assert_eq!(folding(&inbox), Some(Folding::Expanded));

    command(&mut inbox, key("up"));
    assert_eq!(selected(inbox.view()), Some("docs"));
    command(&mut inbox, key("down"));
    assert_eq!(at_heading(inbox.view()).as_deref(), Some("widgets/0.19"));
}

#[test]
fn the_keys_go_back_to_the_tile_when_the_heading_they_are_at_is_gone() {
    let mut inbox = with_folders();
    let releases = InboxCommand::SelectHeading {
        heading: heading(&["releases"]),
    };
    command(&mut inbox, releases);

    let docs = group(WIDGETS_GROUP, "widgets", vec![aged("docs", 2, READ)]);
    let events = inbox.handle(
        InboxInput::Review(group_changed(SECOND_REVISION, docs)),
        morning(),
    );

    assert_eq!(events, []);
    assert_eq!(at_heading(inbox.view()), None);
    assert_eq!(selected(inbox.view()), Some("docs"));
}

#[test]
fn a_search_finds_a_row_by_its_folder_and_looks_under_a_collapsed_heading() {
    let mut inbox = with_folders();
    command(&mut inbox, toggle(&["0.19"]));
    let mut searched = |query: &str| {
        let query = query.to_owned();
        command(&mut inbox, InboxCommand::Search { query });
        drawn(inbox.view())
    };

    let in_0_19 = ["widgets/0.19/", "login", "  0.20/spike", "main"];
    assert_eq!(searched("0.19"), in_0_19);
    assert_eq!(searched("widgets/0.19/login"), in_0_19[..3]);
    assert_eq!(searched("widgets/0.20/spike"), in_0_19[..3]);
    assert_eq!(searched("releases fix"), ["widgets/releases/0.18/", "fix"]);
}

#[test]
fn a_collapsed_heading_with_nothing_that_needs_me_under_it_has_no_dot() {
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "widgets",
        vec![
            aged("docs", 1, UNREAD),
            in_folders(&["0.19"], aged("main", 2, READ)),
        ],
    )]);

    command(&mut inbox, toggle(&["0.19"]));

    assert_eq!(
        drawn(inbox.view()),
        ["widgets/", "docs", "widgets/0.19/ +1"]
    );
}

#[test]
fn a_search_that_ends_expands_the_heading_over_the_row_it_is_on() {
    let cleared = InboxCommand::Search {
        query: String::new(),
    };
    for ending in [InboxCommand::CloseSearch, cleared] {
        let mut inbox = with_folders();
        command(&mut inbox, toggle(&["0.19"]));
        command(&mut inbox, toggle(&["releases", "0.18"]));
        command(&mut inbox, toggle(&["releases"]));
        let query = "fix".to_owned();
        command(&mut inbox, InboxCommand::Search { query });
        assert_eq!(selected(inbox.view()), Some("fix"));

        let ended = command(&mut inbox, ending);

        assert!(
            !ended
                .iter()
                .any(|event| matches!(event, InboxEvent::Selected(_))),
            "the selection stays: {ended:?}"
        );
        assert_eq!(selected(inbox.view()), Some("fix"));
        assert_eq!(
            drawn(inbox.view()),
            [
                "widgets/",
                "docs",
                "widgets/0.19/ +3 *",
                "widgets/releases/ +1",
                "widgets/releases/0.18/",
                "fix",
            ],
            "and what I collapsed elsewhere stays collapsed"
        );
    }
}

#[test]
fn a_selected_row_that_comes_under_a_collapsed_heading_leaves_it_collapsed_and_stays_selected() {
    let scratch = || aged("scratch", 1, READ);
    let main = || in_folders(&["0.19"], aged("main", 2, READ));
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "widgets",
        vec![scratch(), main()],
    )]);
    command(&mut inbox, toggle(&["0.19"]));
    assert_eq!(selected(inbox.view()), Some("scratch"));

    let adopted = vec![in_folders(&["0.19"], scratch()), main()];
    let events = inbox.handle(
        InboxInput::Review(group_changed(
            SECOND_REVISION,
            group(WIDGETS_GROUP, "widgets", adopted),
        )),
        morning(),
    );

    assert_eq!(events, []);
    assert_eq!(drawn(inbox.view()), ["widgets/0.19/ +2"]);
    assert_eq!(at_heading(inbox.view()).as_deref(), Some("widgets/0.19"));
    command(&mut inbox, InboxCommand::Expand);
    assert_eq!(selected(inbox.view()), Some("scratch"));
}

/// A session that runs since an hour before the morning.
fn session(id: &str, name: &str, prompt: Option<&str>) -> Session {
    Session {
        id: SessionId::from(id),
        place: Place::Free,
        name: name.to_owned(),
        terminal: name.to_owned(),
        state: TerminalState::Live,
        directory: "/work/one".into(),
        branch: None,
        prompt: prompt.map(str::to_owned),
        started_at: an_hour_ago(),
        agent: None,
        conversation: None,
        role: komrade_sessions_api::SessionRole::Other,
    }
}

fn an_hour_ago() -> Timestamp {
    morning() - chrono::TimeDelta::hours(1)
}

fn sessions(run: RunId, revision: u64, sessions: Vec<Session>) -> SessionsMessage {
    StreamMessage::Snapshot(Snapshot {
        run,
        revision: Revision::new(revision),
        state: SessionList {
            sessions,
            terminals: Vec::new(),
        },
    })
}

/// The sessions of a machine that knows none, as when one is only just started.
fn of_no_session() -> InboxInput {
    InboxInput::Sessions(sessions(run(), FIRST_REVISION, Vec::new()))
}

#[test]
fn a_tile_has_a_line_for_each_session_with_what_the_sessions_say_of_it() {
    let attached = |id: &str, name: &str| Attachment::Session {
        id: SessionId::from(id),
        name: Some(name.to_owned()),
    };
    let one = Row {
        attachments: vec![attached("a1", "one/claude"), attached("b2", "one/shell")],
        ..row("one")
    };
    let mut inbox = holding(vec![group(WIDGETS_GROUP, "acme/widgets", vec![one])]);
    let said = |inbox: &InboxState| -> Vec<(Option<String>, Option<TerminalView>)> {
        let tile = tiles(inbox.view()).next().expect("a tile");
        let lines = tile.sessions.iter();
        lines.map(|it| (it.about.clone(), it.terminal)).collect()
    };
    assert_eq!(said(&inbox), [], "nobody said how a session stands");

    let about = session("a1", "claude", Some("Why the form fails"));
    let events = inbox.handle(
        InboxInput::Sessions(sessions(run(), SECOND_REVISION, vec![about])),
        morning(),
    );
    assert_eq!(events, []);
    let runs = Some(TerminalView {
        state: TerminalState::Live,
        started_at: an_hour_ago(),
    });
    let with_words = (Some("Why the form fails".to_owned()), runs);
    assert_eq!(said(&inbox), [with_words.clone(), (None, None)]);

    let query = "form fails".to_owned();
    command(&mut inbox, InboxCommand::Search { query });
    assert_eq!(listed(inbox.view()), ["one"], "a search reads it");

    let changed = |revision: u64| {
        InboxInput::Sessions(StreamMessage::Change(Change {
            revision: Revision::new(revision),
            change: SessionListChange::SessionChanged {
                session: Box::new(session("b2", "shell", None)),
            },
        }))
    };
    inbox.handle(changed(FIRST_REVISION), morning());
    assert_eq!(said(&inbox)[1], (None, None), "it is not later");
    inbox.handle(changed(THIRD_REVISION), morning());
    assert_eq!(said(&inbox), [with_words.clone(), (None, runs)]);

    // The search found it by a session, and goes on to list it.
    assert_eq!(inbox.handle(InboxInput::SessionsEnded, morning()), []);
    assert_eq!(listed(inbox.view()), ["one"]);
    assert_eq!(selected(inbox.view()), Some("one"));
    assert_eq!(said(&inbox), [], "the tile stands without its sessions");
    inbox.handle(changed(FOURTH_REVISION), morning());
    assert_eq!(said(&inbox), [], "a change says nothing before a snapshot");

    let about = session("a1", "claude", Some("Why the form fails"));
    let again = sessions(another_run(), FIRST_REVISION, vec![about]);
    inbox.handle(InboxInput::Sessions(again), morning());
    assert_eq!(said(&inbox), [with_words, (None, None)]);
}

#[test]
fn a_session_that_no_row_names_is_said_below_the_list_until_its_row_comes() {
    let of_two = |name: Option<&str>| {
        let attached = name.map(|id| Attachment::Session {
            id: SessionId::from(id),
            name: None,
        });
        let two = Row {
            attachments: attached.into_iter().collect(),
            ..row("two")
        };
        group(WIDGETS_GROUP, "acme/widgets", vec![row("one"), two])
    };
    let started = vec![session("a1", "claude", None), session("b2", "notes", None)];
    let started = InboxInput::Sessions(sessions(run(), FIRST_REVISION, started));

    let mut early = InboxState::new();
    early.handle(started.clone(), morning());
    assert_eq!(
        early.view().sessions_in_no_row,
        [""; 0],
        "review did not say yet which rows there are"
    );

    let mut inbox = holding(vec![of_two(None)]);
    command(&mut inbox, select("two"));
    let before = inbox.view().groups.clone();
    assert_eq!(inbox.handle(started, morning()), []);
    assert_eq!(inbox.view().sessions_in_no_row, ["claude", "notes"]);
    assert_eq!(inbox.view().groups, before, "the list is as it was");

    inbox.handle(
        InboxInput::Review(group_changed(SECOND_REVISION, of_two(Some("a1")))),
        morning(),
    );
    assert_eq!(inbox.view().sessions_in_no_row, ["notes"]);
    assert_eq!(selected(inbox.view()), Some("two"));
    let tile = tiles(inbox.view()).nth(1).expect("the tile of the session");
    assert_eq!(
        tile.sessions.first().map(|it| it.name.as_str()),
        Some("claude")
    );

    command(
        &mut inbox,
        InboxCommand::Search {
            query: "one".to_owned(),
        },
    );
    assert_eq!(
        inbox.view().sessions_in_no_row,
        ["notes"],
        "a row that is not listed has its session all the same"
    );
    inbox.handle(InboxInput::SessionsEnded, morning());
    assert_eq!(inbox.view().sessions_in_no_row, [""; 0]);
}

#[test]
fn next_and_previous_move_through_every_heading_and_tile_and_stop_at_the_ends() {
    let item = Row {
        children: vec![row("under")],
        ..row("item")
    };
    let mut inbox = holding(vec![
        group(GADGETS_GROUP, "acme/gadgets", vec![item]),
        group(WIDGETS_GROUP, "acme/widgets", vec![row("other")]),
    ]);

    let mut step = |step: InboxCommand| {
        command(&mut inbox, step);
        let view = inbox.view();
        let selected = selected(view).map(str::to_owned);
        at_heading(view).or(selected).expect("a line")
    };
    let [next, previous] = [InboxCommand::NextRow, InboxCommand::PreviousRow];

    assert_eq!(step(previous.clone()), "acme/gadgets");
    assert_eq!(step(previous.clone()), "acme/gadgets", "the first line");
    let down: Vec<String> = (0..5).map(|_| step(next.clone())).collect();
    assert_eq!(
        down,
        ["item", "under", "acme/widgets", "other", "other"],
        "it stops at the last line"
    );
    assert_eq!(step(previous.clone()), "acme/widgets");
    assert_eq!(step(previous), "under");

    command(&mut inbox, InboxCommand::PreviousRow);
    assert_eq!(command(&mut inbox, InboxCommand::PreviousRow), []);
    assert_eq!(
        command(&mut inbox, InboxCommand::PreviousRow),
        [InboxEvent::ShowSelected],
        "I may have scrolled away from the first line"
    );
}

#[test]
fn a_row_that_a_key_came_to_is_the_one_i_chose_once_the_selection_rests_there_or_i_go_into_it() {
    // Rows that changed at no moment are listed by their titles.
    let rows = vec![row("first"), row("second"), row("third")];
    let mut inbox = holding(vec![group(WIDGETS_GROUP, "acme/widgets", rows)]);
    let mut handle = |input: InboxInput, now: Timestamp| {
        let events = inbox.handle(input, now);
        (events, inbox.wakes_at())
    };
    let next = || InboxInput::Command(InboxCommand::NextRow);
    let soon = morning() + RESTS_AFTER / 2;
    let rested = soon + RESTS_AFTER;

    let (events, wakes_at) = handle(next(), morning());
    assert_eq!(events, [selected_row("second", SelectedBy::Itself)]);
    assert_eq!(wakes_at, Some(morning() + RESTS_AFTER));
    let (events, wakes_at) = handle(next(), soon);
    assert_eq!(events, [selected_row("third", SelectedBy::Itself)]);
    assert_eq!(wakes_at, Some(rested), "it starts again on each row");

    let too_early = handle(InboxInput::TimePassed, morning() + RESTS_AFTER);
    assert_eq!(too_early, (Vec::new(), Some(rested)));
    let (events, _) = handle(next(), morning() + RESTS_AFTER);
    assert_eq!(events, [InboxEvent::ShowSelected], "it is the last line");
    let (events, wakes_at) = handle(InboxInput::TimePassed, rested);
    assert_eq!(events, [selected_row("third", SelectedBy::Me)]);
    assert_eq!(wakes_at, None);

    let back = InboxInput::Command(InboxCommand::PreviousRow);
    handle(back, rested);
    let (events, wakes_at) = handle(InboxInput::KeysLeft, rested);
    assert_eq!(events, [selected_row("second", SelectedBy::Me)]);
    assert_eq!(wakes_at, None);
}

#[test]
fn a_click_selects_a_listed_row_and_no_other() {
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("one"), row("two")],
    )]);

    command(
        &mut inbox,
        InboxCommand::SelectRow {
            row: RowId::new("two"),
        },
    );
    assert_eq!(selected(inbox.view()), Some("two"));

    command(
        &mut inbox,
        InboxCommand::SelectRow {
            row: RowId::new("gone"),
        },
    );
    assert_eq!(selected(inbox.view()), Some("two"));
}

#[test]
fn the_selection_stays_on_its_row_when_rows_come_before_it() {
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("one"), row("two")],
    )]);
    command(&mut inbox, InboxCommand::NextRow);

    inbox.handle(
        InboxInput::Review(group_changed(
            SECOND_REVISION,
            group(
                WIDGETS_GROUP,
                "acme/widgets",
                vec![row("new"), row("one"), row("two")],
            ),
        )),
        morning(),
    );

    let view = inbox.view();
    assert_eq!(listed(view), ["new", "one", "two"]);
    assert_eq!(selected(view), Some("two"));
}

#[test]
fn the_selection_goes_to_the_row_that_took_the_place_of_one_that_left() {
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("one"), row("two"), row("three")],
    )]);
    command(&mut inbox, InboxCommand::NextRow);

    inbox.handle(
        InboxInput::Review(group_changed(
            SECOND_REVISION,
            group(
                WIDGETS_GROUP,
                "acme/widgets",
                vec![row("one"), row("three")],
            ),
        )),
        morning(),
    );

    assert_eq!(selected(inbox.view()), Some("three"));
}

#[test]
fn the_selection_goes_to_the_last_row_when_the_last_one_left_and_to_nothing_when_all_did() {
    let mut inbox = holding(vec![
        group(GADGETS_GROUP, "acme/gadgets", vec![row("one")]),
        group(WIDGETS_GROUP, "acme/widgets", vec![row("two")]),
    ]);
    command(&mut inbox, select("two"));

    let removed = |revision: u64, group: &str| {
        StreamMessage::Change(Change {
            revision: Revision::new(revision),
            change: InboxChange::GroupRemoved {
                group: group.to_owned(),
            },
        })
    };
    inbox.handle(
        InboxInput::Review(removed(SECOND_REVISION, WIDGETS_GROUP)),
        morning(),
    );
    assert_eq!(selected(inbox.view()), Some("one"));

    inbox.handle(
        InboxInput::Review(removed(THIRD_REVISION, GADGETS_GROUP)),
        morning(),
    );
    let view = inbox.view();
    assert_eq!(selected(view), None);
    assert_eq!(view.empty, Some(Empty::NoRows));
}

const OUTSIDE_GROUP: &str = "directory:/work";
const PROJECT_GROUP: &str = "project:platform";

/// The selection on `two` of the three rows of a group that comes before the one of the project they go to.
fn on_a_row_that_moves() -> InboxState {
    let mut inbox = holding(vec![group(
        OUTSIDE_GROUP,
        "/work",
        vec![row("one"), row("two"), row("three")],
    )]);
    command(&mut inbox, select("two"));
    inbox
}

fn group_removed(revision: u64, group: &str) -> InboxMessage {
    StreamMessage::Change(Change {
        revision: Revision::new(revision),
        change: InboxChange::GroupRemoved {
            group: group.to_owned(),
        },
    })
}

fn in_the_project(revision: u64) -> InboxMessage {
    let rows = vec![row("one"), row("two"), row("three")];
    group_changed(revision, group(PROJECT_GROUP, "platform", rows))
}

#[test]
fn the_selection_follows_its_row_to_another_group_whichever_change_comes_first() {
    let mut inbox = on_a_row_that_moves();
    inbox.handle(
        InboxInput::Review(in_the_project(SECOND_REVISION)),
        morning(),
    );
    let left = group_removed(THIRD_REVISION, OUTSIDE_GROUP);
    inbox.handle(InboxInput::Review(left), morning());
    assert_eq!(selected(inbox.view()), Some("two"));
    assert_eq!(inbox.view().groups[0].id, PROJECT_GROUP);

    let mut inbox = on_a_row_that_moves();
    let rest = group(OUTSIDE_GROUP, "/work", vec![row("one"), row("three")]);
    let left = inbox.handle(
        InboxInput::Review(group_changed(SECOND_REVISION, rest)),
        morning(),
    );
    assert_eq!(left, [selected_row("three", SelectedBy::Itself)]);
    // The one that took its place leaves as well.
    let gone = group_removed(THIRD_REVISION, OUTSIDE_GROUP);
    inbox.handle(InboxInput::Review(gone), morning());
    assert_eq!(selected(inbox.view()), None);
    let back = inbox.handle(
        InboxInput::Review(in_the_project(FOURTH_REVISION)),
        morning(),
    );
    assert_eq!(back, [selected_row("two", SelectedBy::Itself)]);
    assert_eq!(selected(inbox.view()), Some("two"));
    assert_eq!(inbox.view().groups[0].id, PROJECT_GROUP);
}

#[test]
fn the_selection_does_not_go_back_to_a_row_when_i_selected_another_one_or_a_minute_later() {
    let without_it = || {
        let rest = group(OUTSIDE_GROUP, "/work", vec![row("one"), row("three")]);
        InboxInput::Review(group_changed(SECOND_REVISION, rest))
    };

    let mut inbox = on_a_row_that_moves();
    inbox.handle(without_it(), morning());
    command(&mut inbox, select("one"));
    let moved = InboxInput::Review(in_the_project(THIRD_REVISION));
    inbox.handle(moved.clone(), morning());
    assert_eq!(selected(inbox.view()), Some("one"));

    let mut inbox = on_a_row_that_moves();
    inbox.handle(without_it(), morning());
    let heading = HeadingId {
        group: OUTSIDE_GROUP.to_owned(),
        path: Vec::new(),
    };
    command(&mut inbox, InboxCommand::SelectHeading { heading });
    inbox.handle(moved.clone(), morning());
    assert_eq!(selected(inbox.view()), Some("three"));

    let mut inbox = on_a_row_that_moves();
    inbox.handle(without_it(), morning());
    let later = morning() + chrono::TimeDelta::seconds(61);
    inbox.handle(moved, later);
    assert_eq!(selected(inbox.view()), Some("three"));
}

#[test]
fn the_selection_follows_a_worktree_that_nobody_adopted_into_its_project() {
    let outside = Row {
        adoption: None,
        can_join: Vec::new(),
        full_title: None,
        ..not_adopted("spike", "spike", READ)
    };
    let id = outside.id.clone();
    let mut inbox = holding(vec![group(OUTSIDE_GROUP, "/work", vec![outside])]);
    let left = group_removed(SECOND_REVISION, OUTSIDE_GROUP);
    inbox.handle(InboxInput::Review(left), morning());
    let rows = vec![row("main"), not_adopted("spike", "spike", READ)];
    let moved = group_changed(THIRD_REVISION, group(PROJECT_GROUP, "platform", rows));
    inbox.handle(InboxInput::Review(moved), morning());

    assert_eq!(selected(inbox.view()), Some(id.as_str()));
    assert_eq!(line(&inbox), None, "it is a tile while I am on it");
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
    let mut inbox = holding(groups());
    command(&mut inbox, InboxCommand::NextRow);

    inbox.handle(
        InboxInput::Review(StreamMessage::Resync(snapshot_of(
            run(),
            SECOND_REVISION,
            groups(),
        ))),
        morning(),
    );
    assert_eq!(selected(inbox.view()), Some("two"));

    inbox.handle(
        InboxInput::Review(StreamMessage::Snapshot(snapshot_of(
            another_run(),
            FIRST_REVISION,
            groups(),
        ))),
        morning(),
    );
    assert_eq!(selected(inbox.view()), Some("two"));
}

#[test]
fn a_change_that_is_not_later_than_what_the_inbox_holds_is_left_out() {
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("held")],
    )]);

    inbox.handle(
        InboxInput::Review(group_changed(
            FIRST_REVISION,
            group(WIDGETS_GROUP, "acme/widgets", vec![row("older")]),
        )),
        morning(),
    );
    assert_eq!(listed(inbox.view()), ["held"]);

    inbox.handle(
        InboxInput::Review(group_changed(
            SECOND_REVISION,
            group(WIDGETS_GROUP, "acme/widgets", vec![row("newer")]),
        )),
        morning(),
    );
    assert_eq!(listed(inbox.view()), ["newer"]);
}

#[test]
fn a_change_of_another_run_counts_from_the_snapshot_of_that_run() {
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("held")],
    )]);
    inbox.handle(
        InboxInput::Review(group_changed(
            THIRD_REVISION,
            group(
                WIDGETS_GROUP,
                "acme/widgets",
                vec![row("late in the first run")],
            ),
        )),
        morning(),
    );

    inbox.handle(
        InboxInput::Review(StreamMessage::Snapshot(snapshot_of(
            another_run(),
            FIRST_REVISION,
            vec![group(
                WIDGETS_GROUP,
                "acme/widgets",
                vec![row("the other run")],
            )],
        ))),
        morning(),
    );
    inbox.handle(
        InboxInput::Review(group_changed(
            SECOND_REVISION,
            group(WIDGETS_GROUP, "acme/widgets", vec![row("its first change")]),
        )),
        morning(),
    );

    assert_eq!(listed(inbox.view()), ["its first change"]);
}

#[test]
fn a_change_before_any_snapshot_is_left_out() {
    let mut inbox = listing_all();

    inbox.handle(
        InboxInput::Review(group_changed(
            FIRST_REVISION,
            group(WIDGETS_GROUP, "acme/widgets", vec![row("early")]),
        )),
        morning(),
    );

    assert_eq!(listed(inbox.view()), [] as [&str; 0]);
}

/// Two items: a worktree called `login` on `feat/login` with the pull request 12 of `robin`, and one row under
/// it; and a worktree called `scratch` with nothing else.
fn login_and_scratch() -> Vec<Group> {
    let login = Row {
        attachments: vec![
            branch("feat/login", Some("main")),
            Attachment::PullRequest(pull_request(LOGIN_PULL_REQUEST, "Add the form", "robin")),
        ],
        children: vec![row(STACKED_ON_LOGIN)],
        ..row(LOGIN)
    };
    vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![login, row(SCRATCH)],
    )]
}

#[test]
fn a_search_keeps_the_items_that_have_every_word_in_any_order() {
    let mut inbox = holding(login_and_scratch());
    let mut searched = |query: &str| {
        command(
            &mut inbox,
            InboxCommand::Search {
                query: query.to_owned(),
            },
        );
        inbox
            .view()
            .groups
            .iter()
            .flat_map(|group| group.tiles())
            .map(|row| row.title.clone())
            .collect::<Vec<_>>()
    };

    let the_stack = [LOGIN, STACKED_ON_LOGIN];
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
    assert_eq!(searched(SCRATCH), [SCRATCH]);
    assert_eq!(
        searched("widgets"),
        [LOGIN, STACKED_ON_LOGIN, SCRATCH],
        "the title of the group"
    );
    assert_eq!(searched("widgets scratch"), [SCRATCH]);
    assert_eq!(searched("   "), [LOGIN, STACKED_ON_LOGIN, SCRATCH]);
}

#[test]
fn a_search_that_keeps_nothing_says_so_and_closing_it_lists_everything_again() {
    let mut inbox = holding(login_and_scratch());

    command(&mut inbox, InboxCommand::OpenSearch);
    command(
        &mut inbox,
        InboxCommand::Search {
            query: "nowhere".to_owned(),
        },
    );
    let view = inbox.view();
    assert_eq!(view.empty, Some(Empty::NoneKept));
    assert_eq!(selected(view), None);
    assert_eq!(view.all, 0, "the numbers count what is listed");

    command(&mut inbox, InboxCommand::CloseSearch);
    let view = inbox.view();
    assert_eq!(view.search, None);
    assert_eq!(listed(view), [LOGIN, STACKED_ON_LOGIN, SCRATCH]);
    assert_eq!(selected(view), Some(LOGIN));
}

#[test]
fn the_selection_follows_the_search_and_stays_when_the_search_ends() {
    let mut inbox = holding(login_and_scratch());

    command(
        &mut inbox,
        InboxCommand::Search {
            query: SCRATCH.to_owned(),
        },
    );
    assert_eq!(selected(inbox.view()), Some(SCRATCH));

    command(&mut inbox, InboxCommand::CloseSearch);
    assert_eq!(selected(inbox.view()), Some(SCRATCH));
}

#[test]
fn the_keys_are_text_while_they_are_in_the_search_field() {
    let key = |key: &str, focus: Focus| {
        command_for(COMMANDS, key, focus).or_else(|| bound_to(&FIELD_KEYS, key, focus))
    };

    assert_eq!(key("j", Focus::Commands), Some(InboxCommand::NextRow));
    assert_eq!(key("k", Focus::Commands), Some(InboxCommand::PreviousRow));
    assert_eq!(key("/", Focus::Commands), Some(InboxCommand::OpenSearch));
    assert_eq!(
        key("escape", Focus::Commands),
        Some(InboxCommand::CloseSearch)
    );

    assert_eq!(key("j", Focus::Text), None);
    assert_eq!(key("enter", Focus::Text), Some(InboxCommand::KeepSearch));
    assert_eq!(key("down", Focus::Text), Some(InboxCommand::KeepSearch));
    assert_eq!(key("escape", Focus::Text), Some(InboxCommand::CloseSearch));
}

#[test]
fn opening_the_search_puts_the_keys_in_its_field_and_so_does_a_search_that_starts_with_its_words() {
    let mut inbox = holding(login_and_scratch());

    assert_eq!(
        command(&mut inbox, InboxCommand::OpenSearch),
        [InboxEvent::SearchEntered]
    );
    assert_eq!(
        command(
            &mut inbox,
            InboxCommand::Search {
                query: LOGIN.to_owned(),
            },
        ),
        [],
        "the keys are in the field already"
    );

    let mut typed_into = holding(login_and_scratch());
    assert_eq!(
        command(
            &mut typed_into,
            InboxCommand::Search {
                query: LOGIN.to_owned(),
            },
        ),
        [InboxEvent::SearchEntered]
    );
}

#[test]
fn keeping_a_search_puts_the_keys_back_in_the_list_and_keeps_what_it_lists() {
    let mut inbox = holding(login_and_scratch());
    command(&mut inbox, InboxCommand::OpenSearch);
    command(
        &mut inbox,
        InboxCommand::Search {
            query: SCRATCH.to_owned(),
        },
    );

    let events = command(&mut inbox, InboxCommand::KeepSearch);

    assert_eq!(events, [InboxEvent::SearchLeft]);
    let view = inbox.view();
    assert_eq!(listed(view), [SCRATCH]);
    assert_eq!(
        view.search,
        Some(SearchView {
            query: SCRATCH.to_owned(),
        })
    );

    assert_eq!(
        command(&mut inbox, InboxCommand::OpenSearch),
        [InboxEvent::SearchEntered]
    );
    assert_eq!(
        listed(inbox.view()),
        [SCRATCH],
        "opening it again keeps its words"
    );
}

#[test]
fn keeping_a_search_with_no_word_ends_it() {
    let mut inbox = holding(login_and_scratch());
    command(&mut inbox, InboxCommand::OpenSearch);

    let events = command(&mut inbox, InboxCommand::KeepSearch);

    assert_eq!(events, [InboxEvent::SearchLeft]);
    assert_eq!(inbox.view().search, None);
    assert_eq!(
        command(&mut inbox, InboxCommand::KeepSearch),
        [],
        "with no search, the keys are in the list already"
    );
}

#[test]
fn closing_a_search_puts_the_keys_back_in_the_list() {
    let mut inbox = holding(login_and_scratch());
    command(&mut inbox, InboxCommand::OpenSearch);

    let events = command(&mut inbox, InboxCommand::CloseSearch);

    assert_eq!(events, [InboxEvent::SearchLeft]);
    assert_eq!(inbox.view().search, None);
}

#[test]
fn the_selection_that_moves_is_said_once_with_the_change_that_its_row_names() {
    let mut inbox = holding(login_and_scratch());
    let login = || {
        InboxEvent::Selected(Some(SelectedRow {
            row: RowId::new(LOGIN),
            tile: RowId::new(LOGIN),
            changes: vec![change_ref("feat/login")],
            change: Some(change_ref("feat/login")),
            layout: WorkspaceLayout::IsWorktree,
            worktrees: Vec::new(),
            codes: BTreeMap::new(),
            without_pull_request: Vec::new(),
            by: SelectedBy::Me,
        }))
    };

    assert_eq!(
        command(&mut inbox, select(LOGIN)),
        [login()],
        "it was selected by itself, and now by me"
    );
    assert_eq!(command(&mut inbox, select(LOGIN)), []);
    assert_eq!(
        command(&mut inbox, InboxCommand::NextRow),
        [selected_row(STACKED_ON_LOGIN, SelectedBy::Itself)],
        "a key may only pass it"
    );
    assert_eq!(command(&mut inbox, select(LOGIN)), [login()]);
}

#[test]
fn a_selected_row_that_comes_to_name_a_change_is_said_again_and_so_is_a_selection_that_ends() {
    const NUMBER: u64 = 7;
    let on_its_branch = Row {
        attachments: vec![branch("feat/scratch", None)],
        ..row(SCRATCH)
    };
    let with_pull_request = Row {
        attachments: vec![
            branch("feat/scratch", Some("main")),
            Attachment::PullRequest(pull_request(NUMBER, "Scratch", "robin")),
        ],
        ..row(SCRATCH)
    };
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row(SCRATCH)],
    )]);

    let events = inbox.handle(
        InboxInput::Review(group_changed(
            SECOND_REVISION,
            group(WIDGETS_GROUP, "acme/widgets", vec![on_its_branch]),
        )),
        morning(),
    );
    assert_eq!(
        events,
        [InboxEvent::Selected(Some(SelectedRow {
            row: RowId::new(SCRATCH),
            tile: RowId::new(SCRATCH),
            changes: vec![change_ref("feat/scratch")],
            change: Some(change_ref("feat/scratch")),
            layout: WorkspaceLayout::IsWorktree,
            worktrees: Vec::new(),
            codes: BTreeMap::new(),
            without_pull_request: vec![change_ref("feat/scratch")],
            by: SelectedBy::Itself,
        }))]
    );

    // Its pull request is what the stream of its change says: the row names the same change with it.
    let events = inbox.handle(
        InboxInput::Review(group_changed(
            THIRD_REVISION,
            group(WIDGETS_GROUP, "acme/widgets", vec![with_pull_request]),
        )),
        morning(),
    );
    assert_eq!(events, []);

    let events = inbox.handle(
        InboxInput::Review(StreamMessage::Change(Change {
            revision: Revision::new(THIRD_REVISION + 1),
            change: InboxChange::GroupRemoved {
                group: WIDGETS_GROUP.to_owned(),
            },
        })),
        morning(),
    );
    assert_eq!(events, [InboxEvent::Selected(None)]);
}

/// The changes of the selected row that are said to have no pull request, when `forge` says how its forge stands.
fn without_pull_request(forge: Option<SourceStatus>, attachments: Vec<Attachment>) -> usize {
    let mut on_a_branch = row(SCRATCH);
    on_a_branch.attachments = vec![Attachment::Branch {
        repository: change_ref("feat/scratch").repository,
        branch: "feat/scratch".to_owned(),
        base: None,
    }];
    on_a_branch.attachments.extend(attachments);
    let groups = vec![group(WIDGETS_GROUP, "acme/widgets", vec![on_a_branch])];
    let mut said = snapshot_of(run(), FIRST_REVISION, groups);
    let host = change_ref("feat/scratch").repository.host().to_owned();
    said.state
        .sources
        .extend(forge.map(|status| source(&host, status)));
    let message = InboxInput::Review(StreamMessage::Snapshot(said));
    let events = listing_all().handle(message, morning());
    let selected = events.into_iter().find_map(|event| match event {
        InboxEvent::Selected(selected) => selected,
        _ => None,
    });
    selected.expect("the first row").without_pull_request.len()
}

#[test]
fn a_selected_row_says_that_it_has_no_pull_request_once_its_forge_spoke() {
    let current = || Some(SourceStatus::Current { at: morning() });
    assert_eq!(without_pull_request(current(), Vec::new()), 1);
    assert_eq!(without_pull_request(None, Vec::new()), 1, "it has no forge");
    let old = SourceStatus::Old {
        since: morning(),
        error: ForgeError::NotSignedIn,
    };
    for silent in [SourceStatus::Waiting, old] {
        let not_known = without_pull_request(Some(silent), Vec::new());
        assert_eq!(not_known, 0, "it may never have said anything");
    }
    let one = Attachment::PullRequest(pull_request(7, "Scratch", "robin"));
    assert_eq!(without_pull_request(current(), vec![one]), 0);
}

#[test]
fn a_pull_request_on_a_row_that_names_no_branch_is_in_no_repository_that_the_row_says() {
    let without_branch = Row {
        attachments: vec![Attachment::PullRequest(pull_request(7, "Scratch", "robin"))],
        ..row(SCRATCH)
    };
    let mut inbox = listing_all();

    let events = inbox.handle(
        InboxInput::Review(snapshot(vec![group(
            WIDGETS_GROUP,
            "acme/widgets",
            vec![without_branch],
        )])),
        morning(),
    );

    assert_eq!(events, [selected_row(SCRATCH, SelectedBy::Itself)]);
    let tile = tiles(inbox.view()).next().expect("a tile");
    assert_eq!(
        tile.lines[0].number.as_deref(),
        Some("#7"),
        "the list still shows what the forge said"
    );
}

#[test]
fn inbox_keeps_an_item_that_is_unread_or_has_an_unread_row_under_it_and_all_keeps_every_one() {
    let unread_under = Row {
        state: Some(ReadState::Unread { new: None }),
        ..row("unread under")
    };
    let item = Row {
        state: Some(ReadState::Read),
        children: vec![unread_under],
        ..row("read with an unread one under it")
    };
    let unread = Row {
        state: Some(ReadState::Unread {
            new: Some(NEW_COMMITS),
        }),
        ..row("unread")
    };
    let mut inbox = InboxState::new();
    assert_eq!(inbox.view().filter, Filter::All, "a window starts on it");
    let filter = Filter::Inbox;
    command(&mut inbox, InboxCommand::Show { filter });
    inbox.handle(
        InboxInput::Review(snapshot(vec![group(
            WIDGETS_GROUP,
            "acme/widgets",
            vec![row("nothing to read"), item, unread],
        )])),
        morning(),
    );

    let view = inbox.view();
    assert_eq!(view.filter, Filter::Inbox);
    assert_eq!(
        listed(view),
        ["read with an unread one under it", "unread under", "unread"]
    );
    assert_eq!(
        (view.need_me, view.all),
        (2, 3),
        "the items each view lists"
    );
    let dots: Vec<Option<Dot>> = tiles(view).map(|tile| tile.dot).collect();
    assert_eq!(
        dots,
        [
            None,
            Some(Dot { new: None }),
            Some(Dot {
                new: Some(NEW_COMMITS)
            })
        ]
    );

    command(
        &mut inbox,
        InboxCommand::Show {
            filter: Filter::All,
        },
    );
    assert_eq!(
        listed(inbox.view()),
        [
            "nothing to read",
            "read with an unread one under it",
            "unread under",
            "unread"
        ]
    );
}

#[test]
fn an_item_whose_checks_failed_needs_me_and_the_selected_one_is_listed_and_not_counted() {
    let on = |id: &str, checks: Option<Checks>| Row {
        state: READ,
        attachments: vec![
            Attachment::Worktree {
                path: format!("/work/{id}"),
            },
            Attachment::PullRequest(PullRequest {
                checks,
                ..pull_request(7, id, "robin")
            }),
        ],
        ..row(id)
    };
    let checks = |failed, running| {
        Some(Checks {
            passed: 1,
            failed,
            running,
        })
    };
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![
            on("failed", checks(1, 0)),
            on("passed", checks(0, 0)),
            on("running", checks(0, 1)),
            on("not-said", None),
        ],
    )]);
    command(&mut inbox, select("passed"));

    let filter = Filter::Inbox;
    command(&mut inbox, InboxCommand::Show { filter });

    assert_eq!(listed(inbox.view()), ["failed", "passed"]);
    assert_eq!(inbox.view().need_me, 1);
    command(&mut inbox, select("failed"));
    assert_eq!(listed(inbox.view()), ["failed"]);
}

#[test]
fn an_inbox_in_which_nothing_needs_me_says_so() {
    let mut inbox = InboxState::new();
    let filter = Filter::Inbox;
    command(&mut inbox, InboxCommand::Show { filter });
    let read = group(WIDGETS_GROUP, "acme/widgets", vec![aged("one", 1, READ)]);
    inbox.handle(InboxInput::Review(snapshot(vec![read])), morning());

    assert_eq!(inbox.view().empty, Some(Empty::NothingNeedsMe));
    assert_eq!(inbox.view().need_me, 0);

    let everything = Filter::All;
    command(&mut inbox, InboxCommand::Show { filter: everything });
    assert_eq!(selected(inbox.view()), Some("one"));
    command(&mut inbox, InboxCommand::Show { filter });
    assert_eq!(listed(inbox.view()), ["one"], "the selected one stays");
    assert_eq!(inbox.view().empty, Some(Empty::NothingNeedsMe));

    let query = "one".to_owned();
    command(&mut inbox, InboxCommand::Search { query });
    assert_eq!(inbox.view().empty, None, "the search found it");
    command(&mut inbox, InboxCommand::CloseSearch);
    command(&mut inbox, InboxCommand::Show { filter: everything });
    assert_eq!(inbox.view().empty, None);
}

#[test]
fn an_inbox_does_not_say_that_nothing_needs_me_while_the_window_of_time_leaves_something_out() {
    let old = aged("old", 40, UNREAD);
    let read = aged("one", 1, READ);
    let mut inbox = InboxState::new();
    let changed_in = ChangedIn::LastWeek;
    command(&mut inbox, InboxCommand::ChangeIn { changed_in });
    let widgets = group(WIDGETS_GROUP, "acme/widgets", vec![old, read]);
    inbox.handle(InboxInput::Review(snapshot(vec![widgets])), morning());

    let filter = Filter::Inbox;
    command(&mut inbox, InboxCommand::Show { filter });

    assert_eq!(listed(inbox.view()), ["one"]);
    assert_eq!(inbox.view().need_me, 0);
    assert_eq!(inbox.view().left_out.map(|it| it.items), Some(1));
    assert_eq!(inbox.view().empty, None);
}

#[test]
fn display_options_show_only_the_items_with_a_pull_request_and_say_what_changed() {
    let under = Row {
        attachments: vec![Attachment::PullRequest(pull_request(7, "Below", "robin"))],
        ..row("has one")
    };
    let item = Row {
        children: vec![under],
        ..row("has one under it")
    };
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![row("has none"), item],
    )]);

    let shown = command(
        &mut inbox,
        InboxCommand::ShowItems {
            show: Show::WithPullRequest,
        },
    );
    let again = command(
        &mut inbox,
        InboxCommand::ShowItems {
            show: Show::WithPullRequest,
        },
    );
    let counted = command(
        &mut inbox,
        InboxCommand::CountUnread {
            counts: UnreadCounts::Here,
        },
    );

    let view = inbox.view();
    assert_eq!(view.display, inbox.display());
    assert_eq!(listed(view), ["has one under it", "has one"]);
    assert_eq!(view.all, 1);
    let with_pull_requests = DisplayOptions {
        changed_in: ChangedIn::AnyTime,
        unread_counts: UnreadCounts::Pushed,
        show: Show::WithPullRequest,
    };
    assert_eq!(
        shown,
        [
            InboxEvent::DisplayOptionsChanged(with_pull_requests),
            InboxEvent::Selected(Some(SelectedRow {
                row: RowId::new("has one under it"),
                tile: RowId::new("has one under it"),
                changes: Vec::new(),
                change: None,
                layout: WorkspaceLayout::IsWorktree,
                worktrees: Vec::new(),
                codes: BTreeMap::new(),
                without_pull_request: Vec::new(),
                by: SelectedBy::Itself,
            })),
        ]
    );
    assert_eq!(again, [], "the same value changes nothing");
    assert_eq!(
        counted,
        [InboxEvent::DisplayOptionsChanged(DisplayOptions {
            unread_counts: UnreadCounts::Here,
            ..with_pull_requests
        })]
    );
    let kept = InboxState::with_display(inbox.display());
    assert_eq!(kept.display(), inbox.display());
}

#[test]
fn a_row_shows_what_it_has_attached_and_nothing_it_lacks() {
    let session = SessionId::from("a1b2c3d4");
    let checks = |passed, failed, running| {
        Some(Checks {
            passed,
            failed,
            running,
        })
    };
    let with = |id: &str, attachments: Vec<Attachment>| Row {
        attachments,
        ..row(id)
    };
    let here = || Attachment::Worktree {
        path: "/work/one".to_owned(),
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
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![
            row("plain"),
            with("worktree", vec![here()]),
            with("branch", vec![here(), branch("feat/one", None)]),
            with(
                "session",
                vec![
                    Attachment::Session {
                        id: session.clone(),
                        name: None,
                    },
                    branch("feat/two", None),
                ],
            ),
            with("draft", vec![here(), Attachment::PullRequest(draft)]),
            with("failing", vec![here(), Attachment::PullRequest(failing)]),
            with(
                "passed",
                vec![
                    Attachment::Session {
                        id: session.clone(),
                        name: None,
                    },
                    Attachment::PullRequest(passed),
                ],
            ),
            with("unknown", vec![Attachment::Unknown]),
        ],
    )]);

    inbox.handle(of_no_session(), morning());
    let view = inbox.view();
    let shown: Vec<_> = view.groups[0]
        .tiles()
        .map(|tile| {
            let line = tile.lines.first();
            (
                tile.title.as_str(),
                tile.icon,
                line.map(|line| {
                    (
                        line.icon,
                        line.number.as_deref(),
                        line.title.as_str(),
                        line.checks,
                    )
                }),
                tile.branch.as_deref(),
                tile.sessions.first().map(|session| &session.id),
            )
        })
        .collect();
    let pull_request =
        |icon, number, title, checks| Some((icon, Some(number), title, Some(checks)));
    // Items of which nothing is known are listed by their title.
    let mut expected = vec![
        ("plain", RowIcon::Plain, None, None, None),
        ("worktree", RowIcon::Worktree, None, None, None),
        ("branch", RowIcon::Branch, None, Some("feat/one"), None),
        (
            "session",
            RowIcon::Branch,
            None,
            Some("feat/two"),
            Some(&session),
        ),
        (
            "draft",
            RowIcon::Branch,
            pull_request(RowIcon::Draft, "#3", "A draft", ChecksMark::Running),
            None,
            None,
        ),
        (
            "failing",
            RowIcon::Branch,
            pull_request(RowIcon::PullRequest, "#4", "failing", ChecksMark::Failed),
            None,
            None,
        ),
        (
            "passed",
            RowIcon::Branch,
            pull_request(RowIcon::PullRequest, "#5", "Passed", ChecksMark::Passed),
            None,
            Some(&session),
        ),
        ("unknown", RowIcon::Plain, None, None, None),
    ];
    expected.sort_by_key(|tile| tile.0);
    assert_eq!(shown, expected);
}

/// The group of [`LOGIN`], whose session is `session`, and [`SCRATCH`], which has none.
fn login_in_session(session: Attachment) -> Vec<Group> {
    let login = Row {
        attachments: vec![session, branch("feat/login", None)],
        ..row(LOGIN)
    };
    vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![login, row(SCRATCH)],
    )]
}

#[test]
fn the_main_area_is_about_the_selected_tile_with_its_sessions_by_name() {
    let id = SessionId::from("a1b2c3d4");
    let named = |name: Option<&str>| {
        let session = Attachment::Session {
            id: id.clone(),
            name: name.map(str::to_owned),
        };
        holding(login_in_session(session)).view().main.clone()
    };
    let login = |session: &str| OpenWorkspace {
        row: RowId::new(LOGIN),
        address: None,
        name: LOGIN.to_owned(),
        kind: WorkspaceKind::Workspace,
        sessions: vec![SessionName {
            id: id.clone(),
            name: session.to_owned(),
            started_by: StartedBy::NotKnown,
        }],
        has_changes: true,
        directory: None,
    };

    assert_eq!(named(Some("gmq/main")), Some(login("gmq/main")));
    assert_eq!(named(None), Some(login("a1b2c3d4")));
}

#[test]
fn the_main_area_has_the_address_of_a_workspace_and_none_for_a_worktree_that_nobody_adopted() {
    let address = |adoption: Option<Adoption>| {
        let login = Row {
            full_title: Some("widgets/0.19/login".to_owned()),
            adoption,
            ..row(LOGIN)
        };
        let inbox = holding(vec![group(WIDGETS_GROUP, "acme/widgets", vec![login])]);
        let main = inbox.view().main.clone();
        main.and_then(|main| main.address)
    };
    assert_eq!(address(None), Some("widgets/0.19/login".parse().unwrap()));
    assert_eq!(address(Some(Adoption::NotAdopted)), None);
}

/// The row that the main area is about, with the names of its sessions.
fn main_area(inbox: &InboxState) -> Option<(&str, Vec<&str>)> {
    let main = inbox.view().main.as_ref()?;
    let sessions = main.sessions.iter().map(|it| it.name.as_str());
    Some((main.row.as_str(), sessions.collect()))
}

fn a_session_of_login() -> Vec<Group> {
    login_in_session(Attachment::Session {
        id: SessionId::from("a1b2c3d4"),
        name: Some("claude".to_owned()),
    })
}

#[test]
fn a_tile_that_leaves_by_itself_stays_in_the_main_area_for_a_moment() {
    let mut inbox = holding(a_session_of_login());
    let without = |inbox: &mut InboxState| {
        let rest = group(WIDGETS_GROUP, "acme/widgets", vec![row(SCRATCH)]);
        inbox.handle(
            InboxInput::Review(group_changed(SECOND_REVISION, rest)),
            morning(),
        );
    };
    without(&mut inbox);
    assert_eq!(selected(inbox.view()), Some(SCRATCH));
    assert_eq!(main_area(&inbox), Some((LOGIN, vec!["claude"])));
    let gone_at = inbox.wakes_at().expect("it is gone some time");
    inbox.handle(InboxInput::TimePassed, gone_at);
    assert_eq!(main_area(&inbox), Some((SCRATCH, vec![])));
    assert_eq!(inbox.view().sessions_at, BTreeMap::new());
    assert_eq!(inbox.wakes_at(), None);

    // One that I chose is there at once.
    let mut inbox = holding(a_session_of_login());
    without(&mut inbox);
    command(&mut inbox, select(SCRATCH));
    assert_eq!(main_area(&inbox), Some((SCRATCH, vec![])));
}

#[test]
fn a_forge_that_said_nothing_yet_keeps_nothing_in_the_main_area() {
    let mut inbox = holding(a_session_of_login());
    let forge = Source {
        kind: SourceKind::Forge,
        ..source("forge.example", SourceStatus::Waiting)
    };
    inbox.handle(sources_changed(SECOND_REVISION, vec![forge]), morning());

    let rest = group(WIDGETS_GROUP, "acme/widgets", vec![row(SCRATCH)]);
    let left = InboxInput::Review(group_changed(THIRD_REVISION, rest));
    inbox.handle(left, morning());

    assert_eq!(main_area(&inbox), Some((LOGIN, vec!["claude"])));
    let gone_at = inbox.wakes_at().expect("it is gone some time");
    inbox.handle(InboxInput::TimePassed, gone_at);
    assert_eq!(main_area(&inbox), Some((SCRATCH, vec![])));
}

#[test]
fn a_change_is_gone_a_moment_after_no_row_names_it_and_not_when_it_goes_to_another_group() {
    let on_a_branch = || {
        let mut row = row(LOGIN);
        row.attachments = vec![branch("feature/login", None)];
        row
    };
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![on_a_branch()],
    )]);
    let mut handle = |input: InboxInput, now: Timestamp| {
        let gone = inbox.handle(input, now).into_iter();
        let gone: Vec<_> = gone
            .filter(|it| matches!(it, InboxEvent::ChangesGone(_)))
            .collect();
        (gone, inbox.wakes_at())
    };
    let without = |revision| {
        let empty = group(WIDGETS_GROUP, "acme/widgets", vec![row(SCRATCH)]);
        InboxInput::Review(group_changed(revision, empty))
    };
    let (gone, wakes_at) = handle(without(SECOND_REVISION), morning());
    assert_eq!(gone, []);
    let wakes_at = wakes_at.expect("it is gone some time");
    let elsewhere = group("elsewhere", "elsewhere", vec![on_a_branch()]);
    let elsewhere = InboxInput::Review(group_changed(SECOND_REVISION + 1, elsewhere));
    handle(elsewhere, morning());
    assert_eq!(handle(InboxInput::TimePassed, wakes_at).0, []);

    let gone = InboxInput::Review(group_removed(SECOND_REVISION + 2, "elsewhere"));
    let (gone, again_at) = handle(gone, wakes_at);
    assert_eq!(gone, []);
    let again_at = again_at.expect("it is gone some time");
    let (gone, _) = handle(InboxInput::TimePassed, again_at);
    let login = change_ref("feature/login");
    assert_eq!(gone, [InboxEvent::ChangesGone(vec![login])]);
}

/// The source of the rows, which `looked` so far for what it has.
fn rows_looked_for(looked: Looked) -> Source {
    Source {
        kind: SourceKind::Rows { looked },
        ..source("sessions", SourceStatus::Current { at: morning() })
    }
}

/// The inbox as `run` of the daemon says it, whose source of rows `looked` so far.
fn said_by(run: RunId, revision: u64, looked: Looked, groups: Vec<Group>) -> InboxInput {
    let mut snapshot = snapshot_of(run, revision, groups);
    snapshot.state.sources = vec![rows_looked_for(looked)];
    InboxInput::Review(StreamMessage::Resync(snapshot))
}

#[test]
fn a_daemon_that_starts_again_takes_nothing_out_of_the_main_area_until_it_said_its_rows() {
    let shown = Some((LOGIN, vec!["claude"]));
    let mut inbox = holding(a_session_of_login());
    let mut nothing_yet = snapshot_of(another_run(), FIRST_REVISION, Vec::new());
    nothing_yet.state.sources = vec![Source {
        status: SourceStatus::Waiting,
        ..rows_looked_for(Looked::NotEverywhere)
    }];

    inbox.handle(
        InboxInput::Review(StreamMessage::Resync(nothing_yet)),
        morning(),
    );
    assert_eq!(selected(inbox.view()), None);
    assert_eq!(main_area(&inbox), shown);
    assert_eq!(inbox.wakes_at(), None, "it waits for the source");
    let later = morning() + chrono::TimeDelta::seconds(30);
    inbox.handle(InboxInput::TimePassed, later);
    assert_eq!(main_area(&inbox), shown);

    // The source says that it has them, and then what they are.
    let says = |revision, groups| said_by(another_run(), revision, Looked::Everywhere, groups);
    inbox.handle(says(SECOND_REVISION, Vec::new()), later);
    assert_eq!(main_area(&inbox), shown);
    inbox.handle(says(THIRD_REVISION, a_session_of_login()), later);
    assert_eq!(selected(inbox.view()), Some(LOGIN));
    assert_eq!(main_area(&inbox), shown);
    assert_eq!(inbox.wakes_at(), None);
}

fn only_scratch() -> Vec<Group> {
    vec![group(WIDGETS_GROUP, "acme/widgets", vec![row(SCRATCH)])]
}

/// An inbox that was at the session of `login`, on `feat/login`, when the daemon started again. That one has only
/// `scratch` yet, and searches on.
fn while_it_is_searched() -> InboxState {
    let mut inbox = holding(a_session_of_login());
    let said = said_by(
        another_run(),
        FIRST_REVISION,
        Looked::NotEverywhere,
        only_scratch(),
    );
    assert_eq!(changes_gone(inbox.handle(said, morning())), []);
    inbox
}

fn changes_gone(events: Vec<InboxEvent>) -> Vec<ChangeRef> {
    let gone = events.into_iter().filter_map(|it| match it {
        InboxEvent::ChangesGone(changes) => Some(changes),
        _ => None,
    });
    gone.flatten().collect()
}

#[test]
fn nothing_is_gone_while_the_daemon_searches_for_the_first_time_however_long_that_takes() {
    let mut inbox = while_it_is_searched();
    let shown = Some((LOGIN, vec!["claude"]));

    let much_later = morning() + chrono::TimeDelta::hours(1);
    let events = inbox.handle(InboxInput::TimePassed, much_later);
    assert_eq!(changes_gone(events), []);
    assert_eq!(main_area(&inbox), shown);
    assert_eq!(inbox.wakes_at(), None, "it waits for the search");

    // It ended without them. Their rows may come a moment after it says so.
    let ended = sources_changed(SECOND_REVISION, vec![rows_looked_for(Looked::Everywhere)]);
    assert_eq!(changes_gone(inbox.handle(ended, much_later)), []);
    assert_eq!(main_area(&inbox), shown);
    let gone_at = inbox.wakes_at().expect("they are gone some time");
    let events = inbox.handle(InboxInput::TimePassed, gone_at);
    assert_eq!(changes_gone(events), [change_ref("feat/login")]);
    assert_eq!(main_area(&inbox), Some((SCRATCH, vec![])));
}

#[test]
fn a_search_that_never_ends_keeps_no_session_that_ended_and_nothing_that_i_leave() {
    let mut inbox = while_it_is_searched();
    let nothing_runs = sessions(another_run(), FIRST_REVISION, Vec::new());
    inbox.handle(InboxInput::Sessions(nothing_runs), morning());
    assert_eq!(main_area(&inbox), Some((LOGIN, vec![])), "it ended");

    command(&mut inbox, select(SCRATCH));
    assert_eq!(main_area(&inbox), Some((SCRATCH, vec![])));
}

#[test]
fn a_new_place_to_search_keeps_nothing_after_the_first_search_of_a_run_ended() {
    let mut inbox = holding(a_session_of_login());
    let says = |revision, looked, groups| said_by(run(), revision, looked, groups);
    let there = says(SECOND_REVISION, Looked::Everywhere, a_session_of_login());
    inbox.handle(there, morning());

    let declared = says(THIRD_REVISION, Looked::NotEverywhere, only_scratch());
    inbox.handle(declared, morning());

    let gone_at = inbox.wakes_at().expect("it is gone some time");
    inbox.handle(InboxInput::TimePassed, gone_at);
    assert_eq!(main_area(&inbox), Some((SCRATCH, vec![])));
}

#[test]
fn what_a_daemon_that_searched_everything_does_not_have_is_gone_after_a_moment() {
    let mut inbox = holding(a_session_of_login());
    let said = said_by(
        another_run(),
        FIRST_REVISION,
        Looked::Everywhere,
        only_scratch(),
    );
    inbox.handle(said, morning());

    assert_eq!(main_area(&inbox), Some((LOGIN, vec!["claude"])));
    let a_moment_later = morning() + chrono::TimeDelta::seconds(1);
    inbox.handle(InboxInput::TimePassed, a_moment_later);
    assert_eq!(main_area(&inbox), Some((SCRATCH, vec![])));
}

#[test]
fn a_session_is_at_its_row_until_it_ended_or_is_named_by_none_for_a_moment() {
    let said = |inbox: &mut InboxState, revision, said| {
        inbox.handle(
            InboxInput::Sessions(sessions(run(), revision, said)),
            morning(),
        );
    };
    let claude = || session("a1b2c3d4", "claude", None);
    let unnamed = |inbox: &mut InboxState| {
        let rows = vec![row(LOGIN), row(SCRATCH)];
        let group = group(WIDGETS_GROUP, "acme/widgets", rows);
        inbox.handle(
            InboxInput::Review(group_changed(SECOND_REVISION, group)),
            morning(),
        );
    };

    let mut inbox = holding(a_session_of_login());
    said(&mut inbox, FIRST_REVISION, vec![claude()]);
    unnamed(&mut inbox);
    assert_eq!(main_area(&inbox), Some((LOGIN, vec!["claude"])));
    let gone_at = inbox.wakes_at().expect("it is gone some time");
    inbox.handle(InboxInput::TimePassed, gone_at);
    assert_eq!(main_area(&inbox), Some((LOGIN, vec![])));

    let mut inbox = holding(a_session_of_login());
    said(&mut inbox, FIRST_REVISION, vec![claude()]);
    said(&mut inbox, SECOND_REVISION, Vec::new());
    assert_eq!(main_area(&inbox), Some((LOGIN, vec!["claude"])));
    unnamed(&mut inbox);
    assert_eq!(main_area(&inbox), Some((LOGIN, vec![])), "it ended");
}

#[test]
fn enter_goes_into_a_tile_and_the_main_area_has_the_keys_until_i_go_to_a_line() {
    let mut inbox = with_folders();
    assert_eq!(
        command(&mut inbox, InboxCommand::OpenSelected),
        [InboxEvent::Entered]
    );

    command(&mut inbox, InboxCommand::CollapseOrLeave);
    assert_ne!(at_heading(inbox.view()), None);
    inbox.handle(InboxInput::KeysLeft, morning());
    assert_eq!(at_heading(inbox.view()), None, "the list has no keys");
}

/// The names of the commands that can be done now.
fn offered(inbox: &InboxState) -> Vec<String> {
    let commands = inbox.commands().into_iter();
    commands.map(|offer| offer.title).collect()
}

fn is_offered(inbox: &InboxState, name: &str) -> bool {
    assert!(COMMANDS.iter().any(|it| it.name == name), "{name} is one");
    offered(inbox).iter().any(|title| title == name)
}

#[test]
fn an_inbox_with_no_row_names_every_source_and_any_other_those_that_are_not_current() {
    let sessions = Source {
        id: "sessions".to_owned(),
        title: "Sessions".to_owned(),
        kind: SourceKind::Rows {
            looked: Looked::Everywhere,
        },
        status: SourceStatus::Current { at: morning() },
    };
    let forge = Source {
        id: "forge.example".to_owned(),
        title: "A forge".to_owned(),
        kind: SourceKind::Forge,
        status: SourceStatus::Waiting,
    };
    let named = |groups: Vec<Group>| {
        let mut inbox = holding(groups);
        inbox.handle(
            InboxInput::Review(StreamMessage::Change(Change {
                revision: Revision::new(SECOND_REVISION),
                change: InboxChange::SourcesChanged {
                    sources: vec![sessions.clone(), forge.clone()],
                },
            })),
            morning(),
        );
        (inbox.view().empty, inbox.view().sources.clone())
    };

    assert_eq!(
        named(Vec::new()),
        (
            Some(Empty::NoProject),
            vec![sessions.clone(), forge.clone()]
        )
    );
    let with_a_row = vec![group(PROJECT_GROUP, "platform", vec![row("one")])];
    assert_eq!(named(with_a_row), (None, vec![forge.clone()]));
}

#[test]
fn sources_that_are_other_than_they_were_answer_a_refresh_and_the_same_ones_do_not() {
    let sources = |at: Timestamp| {
        vec![Source {
            id: "forge.example".to_owned(),
            title: "A forge".to_owned(),
            kind: SourceKind::Forge,
            status: SourceStatus::Current { at },
        }]
    };
    let changed = |revision: u64, at: Timestamp| {
        InboxInput::Review(StreamMessage::Change(Change {
            revision: Revision::new(revision),
            change: InboxChange::SourcesChanged {
                sources: sources(at),
            },
        }))
    };
    let mut inbox = holding(Vec::new());
    let later = morning() + chrono::TimeDelta::minutes(1);

    assert_eq!(
        inbox.handle(changed(SECOND_REVISION, morning()), morning()),
        [InboxEvent::RefreshAnswered]
    );
    assert_eq!(
        inbox.handle(changed(THIRD_REVISION, morning()), morning()),
        [],
        "the same sources again say nothing"
    );
    assert_eq!(
        inbox.handle(changed(THIRD_REVISION + 1, later), later),
        [InboxEvent::RefreshAnswered]
    );
    assert_eq!(
        inbox.handle(
            InboxInput::Review(group_changed(
                THIRD_REVISION + 2,
                group(WIDGETS_GROUP, "widgets", Vec::new())
            )),
            later
        ),
        [],
        "a group says nothing of the sources"
    );
}

/// The inbox takes in that its sources are `sources`, as of `revision`.
fn sources_changed(revision: u64, sources: Vec<Source>) -> InboxInput {
    InboxInput::Review(StreamMessage::Change(Change {
        revision: Revision::new(revision),
        change: InboxChange::SourcesChanged { sources },
    }))
}

fn source(id: &str, status: SourceStatus) -> Source {
    Source {
        id: id.to_owned(),
        title: id.to_owned(),
        kind: match id {
            "github.com" => SourceKind::Forge,
            _ => SourceKind::Rows {
                looked: Looked::Everywhere,
            },
        },
        status,
    }
}

#[test]
fn a_refresh_asks_github_unless_it_is_off_or_told_komrade_to_wait() {
    let later = morning() + chrono::TimeDelta::minutes(1);
    let current = || SourceStatus::Current { at: morning() };
    let old = |error| SourceStatus::Old {
        since: morning(),
        error,
    };
    let asked = |sources: Vec<Source>, now| {
        let mut inbox = holding(Vec::new());
        inbox.handle(sources_changed(SECOND_REVISION, sources), morning());
        inbox.asked(now)
    };
    let with_rows = |github| vec![source("sessions", current()), source("github.com", github)];
    let waits = || old(ForgeError::AskedToWait { until: later });

    assert_eq!(asked(with_rows(current()), morning()), Some(Asked::GitHub));
    assert_eq!(
        asked(with_rows(old(ForgeError::NotSignedIn)), morning()),
        Some(Asked::GitHub)
    );
    assert_eq!(
        asked(with_rows(old(ForgeError::SwitchedOff)), morning()),
        Some(Asked::Others)
    );
    assert_eq!(asked(with_rows(waits()), morning()), Some(Asked::Others));
    assert_eq!(asked(with_rows(waits()), later), Some(Asked::GitHub));
    let off_alone = vec![source("github.com", old(ForgeError::SwitchedOff))];
    assert_eq!(asked(off_alone, morning()), None);
    assert_eq!(asked(Vec::new(), morning()), None);
}

#[test]
fn rows_that_are_read_again_do_not_answer_for_github() {
    let later = morning() + chrono::TimeDelta::minutes(1);
    let as_of = |rows, github| {
        vec![
            source("sessions", SourceStatus::Current { at: rows }),
            source("github.com", SourceStatus::Current { at: github }),
        ]
    };
    let mut inbox = holding(Vec::new());
    let first = as_of(morning(), morning());
    inbox.handle(sources_changed(SECOND_REVISION, first), morning());

    let rows_alone = sources_changed(THIRD_REVISION, as_of(later, morning()));
    assert_eq!(inbox.handle(rows_alone, later), []);
    let github_too = sources_changed(THIRD_REVISION + 1, as_of(later, later));
    assert_eq!(
        inbox.handle(github_too, later),
        [InboxEvent::RefreshAnswered]
    );
}

#[test]
fn only_what_can_be_done_now_is_offered() {
    let nothing = listing_all();
    assert_eq!(
        offered(&nothing),
        ["Search the list", "Filter: Inbox", "New workspace"]
    );

    let mut inbox = with_folders();
    let at_a_tile = offered(&inbox);
    assert!(at_a_tile.contains(&"Next workspace".to_owned()));
    for of_a_heading in ["Expand the heading", "Collapse or expand the heading"] {
        assert!(!is_offered(&inbox, of_a_heading), "{of_a_heading}");
    }
    command(&mut inbox, InboxCommand::CollapseOrLeave);
    assert!(is_offered(&inbox, "Expand the heading"));

    assert!(!is_offered(&inbox, "End the search"));
    let query = "main".to_owned();
    command(&mut inbox, InboxCommand::Search { query });
    assert!(is_offered(&inbox, "End the search"));

    assert!(!is_offered(&inbox, "Adopt a worktree"));
    assert!(is_offered(&with_not_adopted(), "Adopt a worktree"));
}

#[test]
fn next_and_previous_workspace_pass_over_the_headings_and_stop_at_the_ends() {
    let mut inbox = with_folders();
    let tiles: Vec<RowId> = tiles(inbox.view()).map(|tile| tile.id.clone()).collect();
    assert!(tiles.len() > 3, "tiles below several headings: {tiles:?}");
    command(&mut inbox, select(tiles[0].as_str()));
    for tile in &tiles[1..] {
        command(&mut inbox, InboxCommand::NextWorkspace);
        assert_eq!(selected(inbox.view()), Some(tile.as_str()));
        assert_eq!(at_heading(inbox.view()), None);
    }
    assert_eq!(
        command(&mut inbox, InboxCommand::NextWorkspace),
        [InboxEvent::ShowSelected]
    );
    for tile in tiles.iter().rev().skip(1) {
        command(&mut inbox, InboxCommand::PreviousWorkspace);
        assert_eq!(selected(inbox.view()), Some(tile.as_str()));
    }
    assert_eq!(
        command(&mut inbox, InboxCommand::PreviousWorkspace),
        [InboxEvent::ShowSelected]
    );
}

#[test]
fn the_filter_of_the_inbox_goes_on_and_off_by_one_command() {
    let mut inbox = holding(login_and_scratch());
    assert_eq!(
        command_for(COMMANDS, "g i", Focus::Commands),
        Some(InboxCommand::ToggleInbox)
    );
    assert_eq!(inbox.view().filter, Filter::All);
    command(&mut inbox, InboxCommand::ToggleInbox);
    assert_eq!(inbox.view().filter, Filter::Inbox);
    command(&mut inbox, InboxCommand::ToggleInbox);
    assert_eq!(inbox.view().filter, Filter::All);
}

/// What the palette offers on the page of everything, under the caption `under`.
fn places(inbox: &InboxState, under: &str) -> Vec<Offer<InboxCommand>> {
    let mut offers = inbox.offers(&Page::EVERYTHING, morning());
    offers.retain(|offer| offer.under == under);
    offers
}

fn titles(offers: &[Offer<InboxCommand>]) -> Vec<&str> {
    offers.iter().map(|offer| offer.title.as_str()).collect()
}

#[test]
fn every_workspace_is_offered_whatever_the_list_leaves_out() {
    let mut inbox = with_folders();
    let all = places(&inbox, "Workspaces");
    assert_eq!(all.len(), tiles(inbox.view()).count());
    let main = all.iter().find(|offer| offer.title == "main");
    let main = main.expect("a workspace in a folder");
    assert_eq!(
        (main.id.as_str(), main.beside.as_str()),
        ("main", "widgets/0.19")
    );
    assert_eq!(main.then, Then::Closes);

    let heading = heading(&["0.19"]);
    command(&mut inbox, InboxCommand::ToggleHeading { heading });
    command(&mut inbox, InboxCommand::ToggleInbox);
    let query = "no such thing".to_owned();
    command(&mut inbox, InboxCommand::Search { query });
    assert_eq!(places(&inbox, "Workspaces").len(), all.len());
}

#[test]
fn sessions_and_pull_requests_are_offered_with_where_they_are() {
    let checks = Some(Checks {
        passed: 1,
        failed: 0,
        running: 2,
    });
    let change = PullRequest {
        checks,
        ..pull_request(LOGIN_PULL_REQUEST, "Add the form", "robin")
    };
    let login = Row {
        attachments: vec![
            a_session(),
            branch("feat/login", None),
            Attachment::PullRequest(change),
        ],
        ..row(LOGIN)
    };
    let inbox = holding(vec![group(WIDGETS_GROUP, "acme/widgets", vec![login])]);
    let row = RowId::new(LOGIN);
    let main = inbox.view().main.clone().expect("a tile is selected");
    let to_the_session = InboxCommand::GoToSession {
        row: row.clone(),
        session: main.sessions[0].id.clone(),
    };

    let sessions = places(&inbox, "Sessions");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].symbol, Some(Symbol::Session));
    assert_eq!(sessions[0].beside, "in login");
    assert_eq!(sessions[0].command, to_the_session);

    let pull_requests = places(&inbox, "Pull requests");
    assert_eq!(titles(&pull_requests), ["Add the form"]);
    assert_eq!(pull_requests[0].right, "widgets #12");
    assert_eq!(pull_requests[0].mark, Some(Mark::Running));
    assert!(pull_requests[0].words.contains("feat/login"));
    assert_eq!(pull_requests[0].command, InboxCommand::GoToChanges { row });
}

#[test]
fn no_two_lines_of_the_palette_have_one_name() {
    let mut inbox = listing_all();
    inbox.handle(InboxInput::Review(fixtures::snapshot()), morning());
    inbox.handle(fixtures_sessions(), morning());
    for page in [Page::EVERYTHING, Page::DISPLAY_OPTIONS] {
        let offers = inbox.offers(&page, morning());
        let mut ids: Vec<&str> = offers.iter().map(|offer| offer.id.as_str()).collect();
        let lines = ids.len();
        assert!(lines > 2);
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), lines);
    }
}

fn fixtures_sessions() -> InboxInput {
    InboxInput::Sessions(fixtures::sessions_at(morning()))
}

#[test]
fn going_to_a_workspace_makes_what_hides_it_give_way() {
    let go = |row: &str| InboxCommand::GoTo {
        row: RowId::new(row),
    };
    let mut folded = with_folders();
    command(&mut folded, select("docs"));
    let in_a_folder = heading(&["0.19"]);
    let fold = InboxCommand::ToggleHeading {
        heading: in_a_folder.clone(),
    };
    command(&mut folded, fold);
    let events = command(&mut folded, go("main"));
    assert_eq!(events[0], InboxEvent::ShowSelected);
    assert_eq!(selected(folded.view()), Some("main"));
    let is_expanded = headings(folded.view())
        .any(|it| it.id == in_a_folder && it.folding == Some(Folding::Expanded));
    assert!(is_expanded);

    let mut searched = holding(login_and_scratch());
    command(&mut searched, InboxCommand::OpenSearch);
    let query = LOGIN.to_owned();
    command(&mut searched, InboxCommand::Search { query });
    let events = command(&mut searched, go(SCRATCH));
    assert!(events.contains(&InboxEvent::SearchLeft), "{events:?}");
    assert_eq!(selected(searched.view()), Some(SCRATCH));
    assert_eq!(searched.view().search, None);

    let before = searched.view().clone();
    assert_eq!(command(&mut searched, go("it is gone")), []);
    assert_eq!(searched.view(), &before);
}

#[test]
fn a_search_that_has_the_workspace_i_go_to_stays() {
    let mut inbox = holding(login_and_scratch());
    let query = SCRATCH.to_owned();
    command(&mut inbox, InboxCommand::Search { query });
    let row = RowId::new(SCRATCH);
    command(&mut inbox, InboxCommand::GoTo { row });
    assert!(inbox.view().search.is_some());
}

#[test]
fn display_options_are_lines_that_go_to_their_next_value() {
    let mut inbox = holding(login_and_scratch());
    let values = |inbox: &InboxState| -> Vec<String> {
        let lines = inbox.offers(&Page::DISPLAY_OPTIONS, morning()).into_iter();
        lines.map(|line| line.right).collect()
    };
    let start = values(&inbox);
    let options = inbox.display();
    assert_eq!(start.len(), 3);
    for (at, round) in [(0, 4), (1, 2), (2, 2)] {
        for turn in 1..=round {
            let line = inbox
                .offers(&Page::DISPLAY_OPTIONS, morning())
                .swap_remove(at);
            assert_eq!(line.then, Then::Stays);
            command(&mut inbox, line.command);
            assert_eq!(values(&inbox)[at] == start[at], turn == round);
        }
    }
    assert_eq!(inbox.display(), options);
}

#[test]
fn the_fixtures_are_an_inbox_as_review_states_one() {
    let inbox = fixtures::inbox();

    let groups: Vec<&str> = inbox.groups.iter().map(|group| group.id.as_str()).collect();
    let mut sorted = groups.clone();
    sorted.sort_unstable();
    assert_eq!(groups, sorted, "review lists its groups by their name");

    let mut inbox = listing_all();
    inbox.handle(InboxInput::Review(fixtures::snapshot()), morning());
    let view = inbox.view();
    let mut names: Vec<&str> = view
        .groups
        .iter()
        .flat_map(|group| group.tiles())
        .map(|row| row.id.as_str())
        .collect();
    let rows = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), rows, "no two rows have one name");
}

/// A row that last changed `days` before the morning, unread when `unread` says so.
fn aged(title: &str, days: i64, state: Option<ReadState>) -> Row {
    Row {
        changed_at: Some(morning() - chrono::TimeDelta::days(days)),
        state,
        ..row(title)
    }
}

const UNREAD: Option<ReadState> = Some(ReadState::Unread { new: None });
const READ: Option<ReadState> = Some(ReadState::Read);

/// Two groups, listed over the last week: an old group with one recent item, and a newer one.
fn aged_inbox() -> InboxState {
    let mut inbox = InboxState::new();
    let changed_in = ChangedIn::LastWeek;
    command(&mut inbox, InboxCommand::ChangeIn { changed_in });
    inbox.handle(
        InboxInput::Review(snapshot(vec![
            group(
                GADGETS_GROUP,
                "acme/gadgets",
                vec![
                    aged("two days", 2, READ),
                    aged("a month", 40, UNREAD),
                    row("nothing known"),
                ],
            ),
            group(
                WIDGETS_GROUP,
                "acme/widgets",
                vec![
                    aged("ten days", 10, READ),
                    aged("today", 0, READ),
                    aged("one day", 1, READ),
                ],
            ),
        ])),
        morning(),
    );
    inbox
}

#[test]
fn the_newest_item_comes_first_in_its_group_and_the_groups_are_in_the_order_of_their_names() {
    let inbox = aged_inbox();

    let view = inbox.view();
    let groups: Vec<&str> = view.groups.iter().map(|group| group.id.as_str()).collect();
    assert_eq!(groups, [GADGETS_GROUP, WIDGETS_GROUP]);
    assert_eq!(listed(view), ["two days", "today", "one day"]);
}

#[test]
fn the_projects_come_before_the_repositories_of_no_project() {
    let platform = |number: u32, rows| {
        let name = format!("platform-{number}");
        group(&format!("project:{name}"), &name, rows)
    };
    let gizmos = "repository:example.com/acme/gizmos";
    let mut inbox = holding(vec![
        group(WIDGETS_GROUP, "acme/widgets", vec![aged("today", 0, READ)]),
        group(gizmos, "acme/gizmos", vec![row("change")]),
        platform(10, vec![aged("one day", 1, READ)]),
        platform(9, vec![not_adopted("notes", "notes", UNREAD)]),
        platform(2, vec![aged("two days", 2, READ)]),
    ]);
    let ids = |inbox: &InboxState| -> Vec<String> {
        inbox.view().groups.iter().map(|it| it.id.clone()).collect()
    };
    let in_order = [
        "project:platform-2",
        "project:platform-9",
        "project:platform-10",
        gizmos,
        WIDGETS_GROUP,
    ];
    assert_eq!(ids(&inbox), in_order);

    let filter = Filter::Inbox;
    command(&mut inbox, InboxCommand::Show { filter });
    assert_eq!(
        ids(&inbox),
        ["project:platform-2"],
        "the selected item stays, and the line of the worktrees goes"
    );
}

#[test]
fn a_pull_request_that_no_workspace_has_is_in_the_inbox_also_when_it_is_read() {
    let alone = Row {
        state: READ,
        attachments: vec![
            branch("fix/form", None),
            Attachment::PullRequest(pull_request(7, "Fix the form", "robin")),
        ],
        ..row("Fix the form")
    };
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![aged("one", 1, READ), alone],
    )]);
    let filter = Filter::Inbox;
    command(&mut inbox, InboxCommand::Show { filter });

    assert_eq!(listed(inbox.view()), ["one", "Fix the form"]);
    assert_eq!(inbox.view().need_me, 1, "the first is only selected");
}

#[test]
fn a_workspace_with_a_pull_request_under_it_that_no_workspace_has_is_in_the_inbox() {
    let stacked = Row {
        state: READ,
        attachments: vec![
            branch("form-2", Some("form")),
            Attachment::PullRequest(pull_request(8, "Check the form", "robin")),
        ],
        ..row("Check the form")
    };
    let workspace = Row {
        attachments: vec![Attachment::Worktree {
            path: "/work/form".to_owned(),
        }],
        children: vec![stacked],
        ..aged("form", 2, READ)
    };
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![aged("one", 1, READ), workspace],
    )]);
    let filter = Filter::Inbox;
    command(&mut inbox, InboxCommand::Show { filter });

    assert_eq!(listed(inbox.view()), ["one", "form", "Check the form"]);
    assert_eq!(inbox.view().need_me, 1);
}

#[test]
fn the_window_of_time_leaves_old_items_out_and_the_last_line_says_how_many_and_how_many_are_unread()
{
    let inbox = aged_inbox();

    let view = inbox.view();
    assert_eq!(
        view.left_out,
        Some(LeftOut {
            items: 3,
            unread: 1,
            changed_in: ChangedIn::LastWeek,
            selected: false,
        })
    );
    assert_eq!(view.all, 3, "the numbers count what is listed");
}

#[test]
fn enter_on_the_last_line_widens_the_window_one_step_and_a_row_widens_nothing() {
    let mut inbox = aged_inbox();
    let on_a_row = command(&mut inbox, InboxCommand::OpenSelected);
    command(
        &mut inbox,
        InboxCommand::SelectRow {
            row: RowId::new(LEFT_OUT),
        },
    );

    let widened = command(&mut inbox, InboxCommand::OpenSelected);

    assert_eq!(on_a_row, [InboxEvent::Entered]);
    assert_eq!(
        widened.first(),
        Some(&InboxEvent::DisplayOptionsChanged(DisplayOptions {
            changed_in: ChangedIn::LastMonth,
            ..DisplayOptions::default()
        }))
    );
    let view = inbox.view();
    assert_eq!(listed(view), ["two days", "today", "one day", "ten days"]);
    assert_eq!(view.left_out.map(|left_out| left_out.items), Some(2));
}

#[test]
fn the_selected_item_stays_while_it_grows_old_and_a_search_looks_past_the_window() {
    let mut inbox = aged_inbox();
    command(
        &mut inbox,
        InboxCommand::SelectRow {
            row: RowId::new("two days"),
        },
    );
    let a_week_on = morning() + chrono::TimeDelta::days(6);
    inbox.handle(InboxInput::Command(InboxCommand::OpenSearch), a_week_on);
    let stays = listed(inbox.view()).contains(&"two days");

    inbox.handle(
        InboxInput::Command(InboxCommand::Search {
            query: "month".to_owned(),
        }),
        a_week_on,
    );

    assert!(stays, "the item I am on is never left out");
    let view = inbox.view();
    assert_eq!(listed(view), ["a month"]);
    let outside: Vec<bool> = tiles(view).map(|tile| tile.outside).collect();
    assert_eq!(outside, [true], "what it found outside the window says so");
}

/// The repository `name` of the workspace `links`, on `fix/links`, with its pull request when `number` names one.
fn repository_of_links(name: &str, number: Option<u64>, state: Option<ReadState>) -> Row {
    let on_its_branch = Attachment::Branch {
        repository: format!("example.com/acme/{name}").parse().unwrap(),
        branch: "fix/links".to_owned(),
        base: Some("main".to_owned()),
    };
    let its_pull_request = number
        .map(|it| Attachment::PullRequest(pull_request(it, "Links name the version", "robin")));
    Row {
        id: format!("worktree:/work/links/{name}"),
        full_title: Some(format!("platform/0.19/links/{name}")),
        attachments: std::iter::once(on_its_branch)
            .chain(its_pull_request)
            .collect(),
        state,
        ..row(name)
    }
}

const NEW: Option<ReadState> = Some(ReadState::Unread {
    new: Some(NEW_COMMITS),
});

/// The workspace `links`, with a session and these repositories.
fn links(repositories: Vec<Row>) -> Row {
    Row {
        folders: vec!["0.19".to_owned()],
        full_title: Some("platform/0.19/links".to_owned()),
        attachments: vec![Attachment::Session {
            id: SessionId::from("a1b2c3d4"),
            name: Some("platform/0.19/links/claude".to_owned()),
        }],
        children: repositories,
        ..row("links")
    }
}

/// A project with the workspace `links` between two others, in one folder.
fn with_links(repositories: Vec<Row>) -> InboxState {
    let beside = |name: &str, days: i64| Row {
        folders: vec!["0.19".to_owned()],
        ..aged(name, days, READ)
    };
    holding(vec![group(
        "project:platform",
        "platform",
        vec![
            beside("before", 1),
            Row {
                changed_at: Some(morning() - chrono::TimeDelta::days(2)),
                ..links(repositories)
            },
            beside("then", 3),
        ],
    )])
}

/// The row that the last of `events` says the selection came to, and who moved it.
fn came_to(events: &[InboxEvent]) -> Option<(&str, SelectedBy)> {
    events.iter().rev().find_map(|event| match event {
        InboxEvent::Selected(selected) => selected.as_ref().map(|it| (it.row.as_str(), it.by)),
        _ => None,
    })
}

fn select(row: &str) -> InboxCommand {
    InboxCommand::SelectRow {
        row: RowId::new(row),
    }
}

const GIZMOS_OF_LINKS: &str = "worktree:/work/links/gizmos";
const WIDGETS_OF_LINKS: &str = "worktree:/work/links/widgets";

#[test]
fn a_workspace_with_several_repositories_is_one_tile_with_a_line_for_each() {
    let mut inbox = with_links(vec![
        repository_of_links("gizmos", Some(20), READ),
        repository_of_links("widgets", Some(21), NEW),
        repository_of_links("notes", None, READ),
    ]);
    inbox.handle(of_no_session(), morning());

    let view = inbox.view();
    assert_eq!(listed(view), ["before", "links", "then"]);
    assert_eq!(counts(view), [3]);
    let tile = tiles(view).nth(1).expect("the workspace");
    let notes = format!("notes, {}", words::WITHOUT_PULL_REQUEST);
    let lines: Vec<_> = tile
        .lines
        .iter()
        .map(|line| (line.number.as_deref(), line.title.as_str(), line.unread))
        .collect();
    assert_eq!(
        lines,
        [
            (Some("#20"), "Links name the version", false),
            (Some("#21"), "Links name the version", true),
            (None, notes.as_str(), false),
        ]
    );
    assert_eq!(
        tile.dot,
        Some(Dot {
            new: Some(NEW_COMMITS)
        })
    );
    assert_eq!(
        tile.sessions.first().map(|it| it.name.as_str()),
        Some("claude")
    );
}

#[test]
fn a_workspace_with_the_row_of_one_repository_shows_its_branch_and_not_the_repository() {
    let card = |repository: Row| {
        let mut inbox = with_links(vec![repository]);
        command(&mut inbox, select("links"));
        let view = inbox.view();
        let tile = tiles(view).nth(1).expect("the workspace");
        let numbers: Vec<_> = tile.lines.iter().map(|it| it.number.clone()).collect();
        (numbers, tile.branch.clone())
    };
    let named_as_the_workspace = Row {
        attachments: vec![branch("links", None)],
        ..repository_of_links("gizmos", None, READ)
    };

    assert_eq!(
        card(repository_of_links("gizmos", None, READ)),
        (vec![], Some("fix/links".to_owned()))
    );
    assert_eq!(card(named_as_the_workspace), (vec![], None));
    assert_eq!(
        card(repository_of_links("gizmos", Some(20), READ)),
        (vec![Some("#20".to_owned())], None)
    );
}

#[test]
fn one_repository_has_no_next_one() {
    let next = |repositories: Vec<Row>| {
        let mut inbox = with_links(repositories);
        command(&mut inbox, select("links"));
        titles(&inbox.commands()).contains(&"Next repository")
    };
    let gizmos = || repository_of_links("gizmos", Some(20), READ);

    assert!(!next(vec![gizmos()]));
    assert!(next(vec![
        gizmos(),
        repository_of_links("notes", None, READ)
    ]));
}

#[test]
fn the_keys_go_from_tile_to_tile_and_a_tile_opens_at_what_is_unread_in_it() {
    let mut inbox = with_links(vec![
        repository_of_links("gizmos", Some(20), READ),
        repository_of_links("widgets", Some(21), NEW),
    ]);

    let to_links = command(&mut inbox, InboxCommand::NextRow);
    assert_eq!(
        came_to(&to_links),
        Some((WIDGETS_OF_LINKS, SelectedBy::Itself))
    );
    assert_eq!(selected(inbox.view()), Some("links"));
    let on = command(&mut inbox, InboxCommand::NextRow);
    assert_eq!(came_to(&on), Some(("then", SelectedBy::Itself)));

    let mut read = with_links(vec![
        repository_of_links("notes", None, READ),
        repository_of_links("gizmos", Some(20), READ),
        repository_of_links("widgets", Some(21), READ),
    ]);
    let to_links = command(&mut read, InboxCommand::NextRow);
    assert_eq!(
        came_to(&to_links),
        Some((GIZMOS_OF_LINKS, SelectedBy::Itself)),
        "its first pull request"
    );
}

#[test]
fn a_line_and_a_key_select_the_tile_at_one_repository_and_name_no_other() {
    let mut inbox = with_links(vec![
        repository_of_links("gizmos", Some(20), NEW),
        repository_of_links("widgets", Some(21), NEW),
    ]);

    let at_a_line = command(&mut inbox, select(WIDGETS_OF_LINKS));
    let named: Vec<_> = at_a_line
        .iter()
        .filter(|event| matches!(event, InboxEvent::Selected(_)))
        .collect();
    assert_eq!(
        named.len(),
        1,
        "one change is opened, so one is read: {named:?}"
    );
    assert_eq!(
        came_to(&at_a_line),
        Some((WIDGETS_OF_LINKS, SelectedBy::Me))
    );
    assert_eq!(inbox.view().repositories, 2);
    assert_eq!(
        inbox
            .view()
            .main
            .as_ref()
            .map(|it| it.sessions[0].name.as_str()),
        Some("claude"),
        "a repository has no session of its own"
    );
    assert_eq!(
        command(&mut inbox, select("links")),
        [],
        "the tile stays where it is"
    );

    assert_eq!(
        command_for(COMMANDS, "e", Focus::Commands),
        Some(InboxCommand::NextRepository)
    );
    let round = command(&mut inbox, InboxCommand::NextRepository);
    assert_eq!(came_to(&round), Some((GIZMOS_OF_LINKS, SelectedBy::Me)));
    assert!(is_offered(&inbox, "Next repository"));

    command(&mut inbox, select("then"));
    assert!(
        !is_offered(&inbox, "Next repository"),
        "it has one repository"
    );
    assert_eq!(command(&mut inbox, InboxCommand::NextRepository), []);
}

/// What a repository of `links` changes.
fn change_of_links(repository: &str) -> ChangeRef {
    ChangeRef {
        repository: format!("example.com/acme/{repository}").parse().unwrap(),
        branch: "fix/links".to_owned(),
    }
}

#[test]
fn a_selected_repository_is_said_with_its_tile_and_every_change_of_it() {
    let mut inbox = with_links(vec![
        repository_of_links("gizmos", Some(20), NEW),
        repository_of_links("widgets", Some(21), NEW),
    ]);

    let events = command(&mut inbox, select(WIDGETS_OF_LINKS));

    let selected = SelectedRow {
        row: RowId::new(WIDGETS_OF_LINKS),
        tile: RowId::new("links"),
        changes: vec![change_of_links("gizmos"), change_of_links("widgets")],
        change: Some(change_of_links("widgets")),
        layout: WorkspaceLayout::HoldsWorktrees,
        worktrees: Vec::new(),
        codes: BTreeMap::new(),
        without_pull_request: Vec::new(),
        by: SelectedBy::Me,
    };
    assert!(
        events.contains(&InboxEvent::Selected(Some(selected))),
        "{events:?}"
    );
}

#[test]
fn coming_to_another_repository_of_the_tile_selects_it_and_coming_to_a_change_elsewhere_nothing() {
    let mut inbox = with_links(vec![
        repository_of_links("gizmos", Some(20), NEW),
        repository_of_links("widgets", Some(21), NEW),
    ]);
    command(&mut inbox, select(WIDGETS_OF_LINKS));
    let mut came = |change: ChangeRef| {
        let events = inbox.handle(InboxInput::CameTo { change }, morning());
        let row = came_to(&events).map(|(row, by)| (row.to_owned(), by));
        (row, selected(inbox.view()).map(str::to_owned))
    };

    let (row, tile) = came(change_of_links("gizmos"));
    assert_eq!(row, Some((GIZMOS_OF_LINKS.to_owned(), SelectedBy::Me)));
    assert_eq!(tile.as_deref(), Some("links"));

    let (row, tile) = came(change_ref("feat/login"));
    assert_eq!(row, None, "no repository of the tile has that change");
    assert_eq!(tile.as_deref(), Some("links"));
}

#[test]
fn a_tile_stays_selected_when_its_repository_leaves_and_the_other_one_is_not_mine() {
    let mut inbox = with_links(vec![
        repository_of_links("gizmos", Some(20), NEW),
        repository_of_links("widgets", Some(21), NEW),
    ]);
    command(&mut inbox, select(WIDGETS_OF_LINKS));

    let left = inbox.handle(
        InboxInput::Review(group_changed(
            SECOND_REVISION,
            group(
                "project:platform",
                "platform",
                vec![
                    aged("before", 1, READ),
                    links(vec![repository_of_links("gizmos", Some(20), NEW)]),
                ],
            ),
        )),
        morning(),
    );

    assert_eq!(selected(inbox.view()), Some("links"));
    assert_eq!(came_to(&left), Some((GIZMOS_OF_LINKS, SelectedBy::Itself)));
}

#[test]
fn a_tile_under_another_says_how_it_came_there() {
    let on = |id: &str, name: &str, base: &str, more: Vec<Attachment>| Row {
        attachments: std::iter::once(branch(name, Some(base)))
            .chain(more)
            .collect(),
        ..row(id)
    };
    let here = || {
        vec![Attachment::Worktree {
            path: "/work/one".to_owned(),
        }]
    };
    let with_no_workspace = vec![Attachment::PullRequest(pull_request(
        14, "The docs", "robin",
    ))];
    let item = Row {
        children: vec![
            on("below", "base", "main", here()),
            Row {
                children: vec![on("The docs", "docs", "api", with_no_workspace)],
                ..on("api", "api", "authz", here())
            },
            on("spike", "spike", "main", here()),
            row("a note"),
        ],
        ..on("authz", "authz", "base", here())
    };
    let inbox = holding(vec![group(WIDGETS_GROUP, "acme/widgets", vec![item])]);
    assert_eq!(
        counts(inbox.view()),
        [5],
        "a pull request with no workspace is not counted as one"
    );

    let said: Vec<(&str, TileKind, Option<String>)> = tiles(inbox.view())
        .map(|tile| {
            let under = tile.under.as_ref().map(komrade_hq_inbox::words::under);
            (tile.title.as_str(), tile.kind, under)
        })
        .collect();
    let says = |words: &str| Some(words.to_owned());
    assert_eq!(
        said,
        [
            ("authz", TileKind::Workspace, None),
            ("below", TileKind::Workspace, says("under authz")),
            ("api", TileKind::Workspace, says("on authz")),
            ("The docs", TileKind::NoWorkspace, says("on api")),
            ("spike", TileKind::Workspace, says("from authz")),
            ("a note", TileKind::Workspace, None),
        ]
    );
}

/// A worktree of the project `platform` that nobody adopted, at `name` below its directory, on `branch_name`.
fn not_adopted(name: &str, branch_name: &str, state: Option<ReadState>) -> Row {
    let (folders, title) = match name.rsplit_once('/') {
        Some((folders, title)) => (folders.split('/').map(str::to_owned).collect(), title),
        None => (Vec::new(), name),
    };
    Row {
        id: format!("worktree:/work/{name}"),
        folders,
        full_title: Some(format!("platform/{name}")),
        adoption: Some(Adoption::NotAdopted),
        attachments: vec![
            Attachment::Worktree {
                path: format!("/work/{name}"),
            },
            branch(branch_name, None),
        ],
        state,
        ..row(title)
    }
}

fn with(mut row: Row, attachment: Attachment) -> Row {
    row.attachments.push(attachment);
    row
}

fn a_session() -> Attachment {
    Attachment::Session {
        id: SessionId::from("a1b2c3d4"),
        name: None,
    }
}

/// A project with a workspace, and with three worktrees that nobody adopted and in which nothing goes on, one of them
/// under the workspace.
fn with_not_adopted() -> InboxState {
    let main = Row {
        children: vec![not_adopted("0.20/spike", "spike", READ)],
        ..aged("main", 1, READ)
    };
    holding(vec![group(
        "project:platform",
        "platform",
        vec![
            main,
            not_adopted("0.19/fix_retry", "fix/retry", UNREAD),
            not_adopted("notes", "notes", READ),
        ],
    )])
}

/// How many worktrees the line of the first group says, and whether it has a dot.
fn line(inbox: &InboxState) -> Option<(usize, bool)> {
    let line = inbox.view().groups.first()?.not_adopted.as_ref()?;
    Some((line.worktrees, line.dot.is_some()))
}

/// The page of the palette that `events` ask for, and what is typed in it.
fn asked(events: Vec<InboxEvent>) -> (Page, String) {
    match <[InboxEvent; 1]>::try_from(events) {
        Ok([InboxEvent::PageAsked { page, query }]) => (page, query),
        other => panic!("one page: {other:?}"),
    }
}

/// The page of the worktrees of the first project that nobody adopted, opened by its key.
fn page_of_the_key(inbox: &mut InboxState) -> Page {
    asked(command(inbox, InboxCommand::OpenNotAdoptedHere)).0
}

#[test]
fn worktrees_that_nobody_adopted_are_behind_one_line_of_their_project() {
    let mut inbox = with_not_adopted();

    assert_eq!(drawn(inbox.view()), ["platform/", "main"]);
    assert_eq!(line(&inbox), Some((3, true)));
    assert_eq!(counts(inbox.view()), [1]);
    assert_eq!(inbox.view().all, 1);
    assert_eq!(
        inbox.view().left_out,
        None,
        "their age leaves none of them out"
    );
    command(&mut inbox, InboxCommand::NextRow);
    assert_eq!(
        selected(inbox.view()),
        Some("main"),
        "the keys pass over them"
    );
}

#[test]
fn a_worktree_in_which_something_goes_on_is_a_tile_in_its_folder() {
    let change = Attachment::PullRequest(pull_request(7, "Retry later", "robin"));
    let items = vec![
        with(not_adopted("0.19/busy", "busy", READ), a_session()),
        with(not_adopted("0.19/reviewed", "reviewed", READ), change),
        not_adopted("0.19/quiet", "quiet", READ),
    ];
    let recent = items.into_iter().map(|item| Row {
        changed_at: Some(morning()),
        ..item
    });
    let inbox = holding(vec![group(
        "project:platform",
        "platform",
        recent.collect(),
    )]);

    assert_eq!(drawn(inbox.view()), ["platform/0.19/", "busy", "reviewed"]);
    assert!(tiles(inbox.view()).all(|tile| tile.kind == TileKind::NotAdopted));
    assert_eq!(line(&inbox), Some((1, false)));
    assert_eq!(counts(inbox.view()), [2]);
}

#[test]
fn a_tile_whose_session_ends_goes_behind_the_line_when_i_leave_it() {
    let busy = with(not_adopted("busy", "busy", READ), a_session());
    let rows = |busy: Row| {
        let recent = Row {
            changed_at: Some(morning()),
            ..busy
        };
        group(
            "project:platform",
            "platform",
            vec![recent, aged("then", 1, READ)],
        )
    };
    let mut inbox = holding(vec![rows(busy)]);
    assert_eq!(selected(inbox.view()), Some("worktree:/work/busy"));

    let ended = rows(not_adopted("busy", "busy", READ));
    inbox.handle(
        InboxInput::Review(group_changed(SECOND_REVISION, ended)),
        morning(),
    );
    assert_eq!(drawn(inbox.view()), ["platform/", "busy", "then"]);
    assert_eq!(line(&inbox), None);

    command(&mut inbox, InboxCommand::NextRow);
    assert_eq!(drawn(inbox.view()), ["platform/", "then"]);
    assert_eq!(line(&inbox), Some((1, false)));
}

#[test]
fn a_search_of_the_inbox_looks_behind_the_line_and_goes_on_in_the_palette() {
    let mut inbox = with_not_adopted();
    let query = "retry 0.19".to_owned();
    command(&mut inbox, InboxCommand::Search { query });

    assert_eq!(drawn(inbox.view()), ["platform/"]);
    assert_eq!(line(&inbox), Some((1, true)));
    assert_eq!(inbox.view().empty, None);

    let (_, query) = asked(command(&mut inbox, InboxCommand::OpenNotAdoptedHere));
    assert_eq!(query, "retry 0.19");
}

#[test]
fn the_worktrees_to_adopt_have_a_page_of_their_own_which_selects_nothing() {
    let mut inbox = with_not_adopted();
    assert_eq!(
        command_for(COMMANDS, "u", Focus::Commands),
        Some(InboxCommand::OpenNotAdoptedHere)
    );

    let (page, query) = asked(command(&mut inbox, InboxCommand::OpenNotAdoptedHere));
    assert_eq!(page.asks, "Adopt a worktree of platform");
    assert_eq!(query, "");
    let worktrees = inbox.offers(&page, morning());
    assert_eq!(
        titles(&worktrees),
        ["0.19/fix_retry", "0.20/spike", "notes"]
    );
    assert_eq!(worktrees[0].right, "fix/retry");
    assert_eq!(worktrees[0].mark, Some(Mark::Unread));
    assert_eq!(worktrees[1].mark, None);
    assert_eq!(selected(inbox.view()), Some("main"));
}

#[test]
fn choosing_a_worktree_says_its_directory() {
    let mut inbox = with_not_adopted();
    let page = page_of_the_key(&mut inbox);
    let spike = inbox.offers(&page, morning()).swap_remove(1);
    assert_eq!(spike.then, Then::Closes);
    assert_eq!(
        command(&mut inbox, spike.command),
        [InboxEvent::WorktreeChosen {
            row: RowId::new("worktree:/work/0.20/spike"),
            directory: "/work/0.20/spike".to_owned(),
        }]
    );
}

#[test]
fn a_page_is_empty_when_the_last_worktree_behind_its_line_leaves() {
    let mut inbox = with_not_adopted();
    let page = page_of_the_key(&mut inbox);

    let adopted = group("project:platform", "platform", vec![aged("main", 1, READ)]);
    inbox.handle(
        InboxInput::Review(group_changed(SECOND_REVISION, adopted)),
        morning(),
    );
    assert_eq!(inbox.offers(&page, morning()), []);
    assert_eq!(line(&inbox), None);
}

#[test]
fn a_pull_request_is_called_with_the_code_of_its_repository_and_found_by_it() {
    let coded = PullRequest {
        code: Some("kp".parse().unwrap()),
        ..pull_request(13, "Ask the policy", "robin")
    };
    let policy = Row {
        attachments: vec![
            Attachment::Worktree {
                path: "/work/policy".to_owned(),
            },
            branch("policy", None),
            Attachment::PullRequest(coded),
        ],
        ..row("policy")
    };
    let mut inbox = holding(vec![group(
        WIDGETS_GROUP,
        "acme/widgets",
        vec![policy, row(SCRATCH)],
    )]);
    for query in ["kp#13", "#13"] {
        let query = query.to_owned();
        command(&mut inbox, InboxCommand::Search { query });
        assert_eq!(listed(inbox.view()), ["policy"]);
    }
    let tile = tiles(inbox.view()).next().expect("a tile");
    assert_eq!(tile.lines[0].number.as_deref(), Some("kp#13"));
}

const FIX_RETRY: &str = "worktree:/work/0.19/fix_retry";

/// An inbox in which I chose to adopt `0.19/fix_retry`, which nobody answered yet.
fn adopting() -> InboxState {
    let mut inbox = with_not_adopted();
    let row = RowId::new(FIX_RETRY);
    command(&mut inbox, InboxCommand::ChooseWorktree { row });
    inbox
}

fn answered(inbox: &mut InboxState, outcome: AdoptionOutcome) -> Vec<InboxEvent> {
    let row = RowId::new(FIX_RETRY);
    inbox.handle(InboxInput::Adoption { row, outcome }, morning())
}

/// Review says that `0.19/fix_retry` is a workspace, under the same row.
fn stated_as_adopted(inbox: &mut InboxState) -> Vec<InboxEvent> {
    let workspace = Row {
        adoption: None,
        can_join: Vec::new(),
        ..not_adopted("0.19/fix_retry", "fix/retry", UNREAD)
    };
    let rows = vec![
        aged("main", 1, READ),
        workspace,
        not_adopted("notes", "notes", READ),
    ];
    let group = group("project:platform", "platform", rows);
    inbox.handle(
        InboxInput::Review(group_changed(SECOND_REVISION, group)),
        morning(),
    )
}

/// What the rest of the app hears when the adopted worktree is selected: it came there by no key and no click of
/// mine on the list, so nothing is read.
fn selected_as_adopted() -> [InboxEvent; 2] {
    let selected = SelectedRow {
        row: RowId::new(FIX_RETRY),
        tile: RowId::new(FIX_RETRY),
        changes: vec![change_ref("fix/retry")],
        change: Some(change_ref("fix/retry")),
        layout: WorkspaceLayout::IsWorktree,
        worktrees: vec![ShownWorktree {
            path: "/work/0.19/fix_retry".to_owned(),
            change: Some(change_ref("fix/retry")),
        }],
        codes: BTreeMap::new(),
        without_pull_request: vec![change_ref("fix/retry")],
        by: SelectedBy::Itself,
    };
    [
        InboxEvent::ShowSelected,
        InboxEvent::Selected(Some(selected)),
    ]
}

fn adopting_on_the_line(inbox: &InboxState) -> Vec<String> {
    let line = inbox.view().groups[0].not_adopted.as_ref();
    line.expect("a line").adopting.clone()
}

#[test]
fn the_line_and_the_page_say_which_worktree_is_being_adopted_and_it_is_asked_once() {
    let mut inbox = adopting();
    assert_eq!(adopting_on_the_line(&inbox), ["0.19/fix_retry"]);
    assert_eq!(selected(inbox.view()), Some("main"));

    let page = page_of_the_key(&mut inbox);
    let worktrees = inbox.offers(&page, morning()).into_iter();
    let marked: Vec<String> = worktrees.map(|it| it.right).collect();
    assert_eq!(marked, ["adopting…", "", ""]);
    let row = RowId::new(FIX_RETRY);
    assert_eq!(
        command(&mut inbox, InboxCommand::ChooseWorktree { row }),
        []
    );
}

#[test]
fn an_adopted_worktree_is_a_selected_tile_once_both_the_answer_and_the_inbox_say_so() {
    let mut answer_first = adopting();
    assert_eq!(answered(&mut answer_first, AdoptionOutcome::Adopted), []);
    assert_eq!(adopting_on_the_line(&answer_first), ["0.19/fix_retry"]);
    assert_eq!(stated_as_adopted(&mut answer_first), selected_as_adopted());

    let mut inbox_first = adopting();
    assert_eq!(stated_as_adopted(&mut inbox_first), []);
    assert_eq!(
        answered(&mut inbox_first, AdoptionOutcome::Adopted),
        selected_as_adopted()
    );

    for inbox in [answer_first, inbox_first] {
        assert_eq!(selected(inbox.view()), Some(FIX_RETRY));
        assert_eq!(adopting_on_the_line(&inbox), Vec::<String>::new());
    }
}

#[test]
fn an_adoption_does_not_take_the_selection_from_a_tile_i_selected_since() {
    let mut inbox = adopting();
    let row = RowId::new("main");
    command(&mut inbox, InboxCommand::SelectRow { row });

    answered(&mut inbox, AdoptionOutcome::Adopted);
    assert_eq!(stated_as_adopted(&mut inbox), []);
    assert_eq!(selected(inbox.view()), Some("main"));
}

/// The toast that `events` say, and nothing else.
fn said(events: Vec<InboxEvent>) -> Toast {
    match <[InboxEvent; 1]>::try_from(events) {
        Ok([InboxEvent::Say(toast)]) => toast,
        other => panic!("one toast: {other:?}"),
    }
}

fn refused(inbox: &mut InboxState, reason: &str) -> Toast {
    let reason = reason.to_owned();
    said(answered(inbox, AdoptionOutcome::Refused { reason }))
}

#[test]
fn that_nobody_knows_whether_a_worktree_was_adopted_is_over_once_it_is_a_workspace() {
    let mut inbox = adopting();
    let reason = "the daemon gave no answer".to_owned();
    let toast = said(answered(&mut inbox, AdoptionOutcome::NotKnown { reason }));
    let title = "It is not known whether 0.19/fix_retry was adopted";
    assert_eq!(toast.title, title);

    let events = stated_as_adopted(&mut inbox);
    assert!(
        events.contains(&InboxEvent::Unsay(toast.about)),
        "{events:?}"
    );
}

/// Review says that the project has nothing any more, and that stays so. Returns what the rest of the app hears then.
fn its_row_goes(inbox: &mut InboxState, unsay: &InboxEvent) -> Vec<InboxEvent> {
    let empty = group("project:platform", "platform", Vec::new());
    let without = InboxInput::Review(group_changed(SECOND_REVISION, empty));
    let events = inbox.handle(without, morning());
    assert!(!events.contains(unsay), "it may only be on its way");
    let later = morning() + chrono::TimeDelta::seconds(1);
    let gone_at = inbox.wakes_at().unwrap_or(later);
    inbox.handle(InboxInput::TimePassed, gone_at)
}

#[test]
fn that_nobody_knows_whether_a_worktree_was_adopted_is_over_once_it_is_gone_and_a_refusal_stays() {
    let reason = || "the daemon gave no answer".to_owned();
    for (outcome, is_over) in [
        (AdoptionOutcome::NotKnown { reason: reason() }, true),
        (AdoptionOutcome::Refused { reason: reason() }, false),
    ] {
        let mut inbox = adopting();
        let unsay = InboxEvent::Unsay(said(answered(&mut inbox, outcome)).about);

        let events = its_row_goes(&mut inbox, &unsay);

        assert_eq!(events.contains(&unsay), is_over);
        assert_eq!(inbox.wakes_at(), None);
    }
}

#[test]
fn a_worktree_that_i_adopt_again_leaves_nothing_of_what_nobody_knew() {
    let mut inbox = adopting();
    let reason = "the daemon gave no answer".to_owned();
    let toast = said(answered(&mut inbox, AdoptionOutcome::NotKnown { reason }));
    let row = RowId::new(FIX_RETRY);
    command(&mut inbox, InboxCommand::ChooseWorktree { row });
    let refused = refused(&mut inbox, "its directory is gone");
    assert_eq!(refused.about, toast.about);

    let unsay = InboxEvent::Unsay(refused.about);
    let events = its_row_goes(&mut inbox, &unsay);

    assert!(!events.contains(&unsay), "why it was refused stays");
}

#[test]
fn a_refusal_is_said_in_the_words_of_the_daemon_and_the_worktree_stays_on_the_page() {
    let mut inbox = adopting();
    let toast = refused(&mut inbox, "its directory is gone");
    assert_eq!(toast.tone, ToastTone::Failed);
    assert_eq!(toast.title, "0.19/fix_retry was not adopted");
    assert_eq!(toast.reason, "its directory is gone");
    assert_eq!(toast.button, None);
    assert_eq!(adopting_on_the_line(&inbox), Vec::<String>::new());
    assert_eq!(selected(inbox.view()), Some("main"));

    let page = page_of_the_key(&mut inbox);
    let refused = inbox.offers(&page, morning()).swap_remove(0);
    assert_eq!(
        (refused.title.as_str(), refused.right.as_str()),
        ("0.19/fix_retry", "fix/retry")
    );
}

#[test]
fn a_taken_name_offers_the_command_to_adopt_it_under_another_one() {
    let mut inbox = adopting();
    let reason = "the name is taken".to_owned();
    let toast = said(answered(
        &mut inbox,
        AdoptionOutcome::NameTaken {
            reason: reason.clone(),
        },
    ));
    assert_eq!(toast.reason, reason);
    let copies = copies(toast);
    assert_eq!(
        copies.as_deref(),
        Some("komrade workspace adopt /work/0.19/fix_retry --name ")
    );
}

#[test]
fn the_copied_command_quotes_a_path_with_a_space() {
    let mut inbox = listing_all();
    let spaced = not_adopted("my notes", "notes", READ);
    let row = RowId::new(&spaced.id);
    let rows = vec![aged("main", 1, READ), spaced];
    let platform = group("project:platform", "platform", rows);
    inbox.handle(InboxInput::Review(snapshot(vec![platform])), morning());
    command(
        &mut inbox,
        InboxCommand::ChooseWorktree { row: row.clone() },
    );

    let reason = "the name is taken".to_owned();
    let outcome = AdoptionOutcome::NameTaken { reason };
    let toast = said(inbox.handle(InboxInput::Adoption { row, outcome }, morning()));
    let copies = copies(toast);
    assert_eq!(
        copies.as_deref(),
        Some("komrade workspace adopt '/work/my notes' --name ")
    );
}

#[test]
fn a_refusal_is_over_when_i_choose_the_worktree_again() {
    let mut inbox = adopting();
    let toast = refused(&mut inbox, "no daemon answers");
    let row = RowId::new(FIX_RETRY);
    let again = command(&mut inbox, InboxCommand::ChooseWorktree { row });
    assert!(again.contains(&InboxEvent::Unsay(toast.about.clone())));

    assert_eq!(refused(&mut inbox, "no daemon answers"), toast);
}

#[test]
fn a_refusal_is_over_when_the_inbox_says_that_the_worktree_was_adopted_after_all() {
    let mut inbox = adopting();
    let toast = refused(&mut inbox, "no daemon answers");
    assert_eq!(
        stated_as_adopted(&mut inbox),
        [InboxEvent::Unsay(toast.about)]
    );
    assert_eq!(selected(inbox.view()), Some("main"));
}

#[test]
fn an_adoption_with_a_warning_selects_the_workspace_and_says_the_warning() {
    let mut inbox = adopting();
    let warning = "its sessions do not say so yet".to_owned();
    let outcome = AdoptionOutcome::AdoptedWithWarning {
        warning: warning.clone(),
    };
    let toast = said(answered(&mut inbox, outcome));
    assert_eq!((toast.tone, toast.reason), (ToastTone::Warning, warning));
    assert_eq!(stated_as_adopted(&mut inbox), selected_as_adopted());
    assert_eq!(selected(inbox.view()), Some(FIX_RETRY));
}

#[test]
fn escape_is_left_to_others_unless_there_is_a_search_to_close() {
    let mut inbox = with_not_adopted();
    assert_eq!(inbox.command_for("escape", Focus::Commands), None);
    let query = "retry".to_owned();
    command(&mut inbox, InboxCommand::Search { query });
    assert_eq!(
        inbox.command_for("escape", Focus::Commands),
        Some(InboxCommand::CloseSearch)
    );
}

#[test]
fn a_worktree_that_nobody_was_asked_to_adopt_is_selected_as_it_is() {
    let mut inbox = adopting();
    assert_eq!(
        answered(&mut inbox, AdoptionOutcome::OnlyShown),
        selected_as_adopted()
    );
    let tile = tiles(inbox.view()).find(|tile| tile.selected);
    assert_eq!(tile.map(|tile| tile.kind), Some(TileKind::NotAdopted));
}

#[test]
fn a_refusal_stays_when_its_project_is_removed() {
    let mut inbox = adopting();
    let toast = refused(&mut inbox, "no daemon answers");
    let in_no_project = Row {
        adoption: None,
        can_join: Vec::new(),
        full_title: None,
        ..not_adopted("0.19/fix_retry", "fix/retry", UNREAD)
    };
    let rows = vec![aged("main", 1, READ), in_no_project];
    let project = group("project:platform", "platform", rows);
    let events = inbox.handle(
        InboxInput::Review(group_changed(SECOND_REVISION, project)),
        morning(),
    );
    assert!(
        !events.contains(&InboxEvent::Unsay(toast.about)),
        "{events:?}"
    );
}

#[test]
fn a_repository_that_joins_or_that_names_no_branch_changes_nothing_of_what_i_chose() {
    let mut inbox = with_links(vec![repository_of_links("widgets", Some(21), NEW)]);
    command(&mut inbox, select("before"));
    command(&mut inbox, select(WIDGETS_OF_LINKS));
    let mut stated = |revision, repositories: Vec<Row>| {
        let rows = vec![aged("before", 1, READ), links(repositories)];
        let group = group("project:platform", "platform", rows);
        let events = inbox.handle(
            InboxInput::Review(group_changed(revision, group)),
            morning(),
        );
        events.into_iter().find_map(|event| match event {
            InboxEvent::Selected(selected) => selected,
            _ => None,
        })
    };

    let joined = stated(
        SECOND_REVISION,
        vec![
            repository_of_links("gizmos", Some(20), NEW),
            repository_of_links("widgets", Some(21), NEW),
        ],
    );
    let joined = joined.expect("the row has another change");
    assert_eq!(joined.row, RowId::new(WIDGETS_OF_LINKS));
    assert_eq!((joined.changes.len(), joined.by), (2, SelectedBy::Me));

    let without_its_branch = Row {
        attachments: Vec::new(),
        ..repository_of_links("widgets", None, None)
    };
    let selected = stated(
        THIRD_REVISION,
        vec![
            repository_of_links("gizmos", Some(20), NEW),
            without_its_branch,
        ],
    );
    let selected = selected.expect("the row names no change");
    assert_eq!(selected.change, None);
    assert_eq!(selected.changes, [change_of_links("gizmos")]);
}

#[test]
fn a_selected_row_says_the_code_of_each_of_its_repositories() {
    let with_a_code = |name: &str, number: u64, code: &str| {
        let mut row = repository_of_links(name, Some(number), READ);
        for attachment in &mut row.attachments {
            if let Attachment::PullRequest(pull_request) = attachment {
                pull_request.code = Some(code.parse().unwrap());
            }
        }
        row
    };
    let mut inbox = with_links(vec![
        with_a_code("gizmos", 20, "g"),
        repository_of_links("widgets", Some(21), READ),
    ]);

    let events = command(&mut inbox, select(WIDGETS_OF_LINKS));

    let codes = events.into_iter().find_map(|event| match event {
        InboxEvent::Selected(selected) => selected.map(|it| it.codes),
        _ => None,
    });
    let repository = change_of_links("gizmos").repository;
    let expected = BTreeMap::from([(repository, "g".parse().unwrap())]);
    assert_eq!(codes, Some(expected));
}

fn work_asked(project: Option<&str>, folders: &[&str]) -> InboxEvent {
    InboxEvent::WorkAsked {
        project: project.map(|name| name.parse().unwrap()),
        folders: folders.iter().map(|name| name.parse().unwrap()).collect(),
    }
}

/// `row` of the project `platform`, in the folder `0.19`.
fn in_0_19(row: Row) -> Row {
    Row {
        folders: vec!["0.19".to_owned()],
        full_title: Some(format!("platform/0.19/{}", row.title)),
        ..row
    }
}

#[test]
fn work_starts_where_the_keys_are_and_with_command_next_to_the_open_workspace() {
    let mut inbox = holding(vec![group(
        PROJECT_GROUP,
        "platform",
        vec![row("docs"), in_0_19(row("login"))],
    )]);
    command(&mut inbox, select("login"));
    let of_the_project = HeadingId {
        group: PROJECT_GROUP.to_owned(),
        path: Vec::new(),
    };
    assert_eq!(
        command(&mut inbox, InboxCommand::StartWork),
        [work_asked(Some("platform"), &["0.19"])]
    );

    let heading = of_the_project.clone();
    command(&mut inbox, InboxCommand::SelectHeading { heading });
    assert_eq!(
        command(&mut inbox, InboxCommand::StartWork),
        [work_asked(Some("platform"), &[])]
    );
    assert_eq!(
        command(&mut inbox, InboxCommand::StartWorkBesideTheOpen),
        [work_asked(Some("platform"), &["0.19"])]
    );
    assert_eq!(
        command(
            &mut inbox,
            InboxCommand::StartWorkUnder {
                heading: of_the_project
            }
        ),
        [work_asked(Some("platform"), &[])]
    );
}

#[test]
fn only_the_heading_of_a_project_has_a_plus_and_elsewhere_no_place_is_named() {
    let mut inbox = holding(vec![
        group(PROJECT_GROUP, "platform", vec![row("one")]),
        group(OUTSIDE_GROUP, "/work", vec![row("two")]),
    ]);
    let starts_work = |group: &str| {
        let mut headings = headings(inbox.view());
        headings
            .find(|it| it.id.group == group)
            .unwrap()
            .starts_work
    };
    assert!(starts_work(PROJECT_GROUP));
    assert!(!starts_work(OUTSIDE_GROUP));

    command(&mut inbox, select("two"));
    assert_eq!(
        command(&mut inbox, InboxCommand::StartWork),
        [work_asked(None, &[])]
    );
}

fn made(workspace: &str) -> InboxInput {
    InboxInput::WorkspaceMade {
        workspace: workspace.parse().unwrap(),
    }
}

#[test]
fn a_workspace_that_is_made_is_selected_once_the_inbox_has_it_unless_i_went_elsewhere() {
    let with_the_made = |revision| {
        let rows = vec![row("one"), row("two"), in_0_19(row("login"))];
        InboxInput::Review(group_changed(
            revision,
            group(PROJECT_GROUP, "platform", rows),
        ))
    };
    let rows = || vec![row("one"), row("two")];
    let mut inbox = holding(vec![group(PROJECT_GROUP, "platform", rows())]);
    command(&mut inbox, select("one"));
    inbox.handle(made("platform/0.19/login"), morning());
    assert_eq!(selected(inbox.view()), Some("one"));
    inbox.handle(with_the_made(SECOND_REVISION), morning());
    assert_eq!(selected(inbox.view()), Some("login"));

    let mut inbox = holding(vec![group(PROJECT_GROUP, "platform", rows())]);
    inbox.handle(made("platform/0.19/login"), morning());
    command(&mut inbox, select("two"));
    inbox.handle(with_the_made(SECOND_REVISION), morning());
    assert_eq!(selected(inbox.view()), Some("two"));

    let query = "o".to_owned();
    let search = InboxInput::Command(InboxCommand::Search { query });
    for types in [InboxInput::Typed, search] {
        let mut inbox = holding(vec![group(PROJECT_GROUP, "platform", rows())]);
        command(&mut inbox, select("one"));
        inbox.handle(made("platform/0.19/login"), morning());
        assert!(inbox.is_to_select());
        inbox.handle(types.clone(), morning());
        assert!(!inbox.is_to_select());
        inbox.handle(with_the_made(SECOND_REVISION), morning());
        assert_eq!(selected(inbox.view()), Some("one"), "{types:?}");
    }

    command(&mut inbox, toggle_in(PROJECT_GROUP, &["0.19"]));
    inbox.handle(made("platform/0.19/login"), morning());
    assert_eq!(
        selected(inbox.view()),
        Some("login"),
        "one that is there is selected at once, and its heading expanded"
    );
}

fn toggle_in(group: &str, path: &[&str]) -> InboxCommand {
    InboxCommand::ToggleHeading {
        heading: HeadingId {
            group: group.to_owned(),
            path: path.iter().map(ToString::to_string).collect(),
        },
    }
}

#[test]
fn a_project_with_nothing_in_it_has_its_heading_with_a_plus_among_the_workspaces_alone() {
    let mut inbox = holding(vec![
        group("project:gadgets", "gadgets", Vec::new()),
        group(PROJECT_GROUP, "platform", vec![row("one")]),
    ]);
    let listed = |inbox: &InboxState| -> Vec<String> {
        headings(inbox.view())
            .map(|it| it.id.group.clone())
            .collect()
    };
    assert_eq!(listed(&inbox), ["project:gadgets", PROJECT_GROUP]);

    let heading = headings(inbox.view()).next().expect("its heading").clone();
    assert!(heading.starts_work);
    assert_eq!((heading.count, heading.folding), (0, None));
    let select = InboxCommand::SelectHeading {
        heading: heading.id,
    };
    command(&mut inbox, select);
    assert_eq!(
        command(&mut inbox, InboxCommand::StartWork),
        [work_asked(Some("gadgets"), &[])]
    );

    command(&mut inbox, InboxCommand::OpenSearch);
    let query = "gadgets".to_owned();
    command(&mut inbox, InboxCommand::Search { query });
    assert_eq!(listed(&inbox), [""; 0]);
}

#[test]
fn the_first_project_is_listed_while_nothing_else_is() {
    let inbox = holding(vec![group("project:gadgets", "gadgets", Vec::new())]);

    assert_eq!(inbox.view().empty, None);
    assert_eq!(headings(inbox.view()).count(), 1);
}

/// The workspace `links` with `gizmos`, which `can_join` can join.
fn links_that_can_take(can_join: &[&str]) -> Row {
    let can_join = can_join.iter();
    Row {
        can_join: can_join
            .map(|name| format!("example.com/acme/{name}").parse().unwrap())
            .collect(),
        ..links(vec![repository_of_links("gizmos", Some(20), READ)])
    }
}

fn holding_links(links: Row) -> InboxState {
    holding(vec![group("project:platform", "platform", vec![links])])
}

/// The commands of the palette that add a repository.
fn additions(inbox: &InboxState) -> Vec<Offer<InboxCommand>> {
    let offers = inbox.commands().into_iter();
    offers
        .filter(|offer| matches!(offer.command, InboxCommand::AddRepository { .. }))
        .collect()
}

/// Adds the first repository that the palette offers to add.
fn add_the_first(inbox: &mut InboxState) -> Vec<InboxEvent> {
    let first = additions(inbox).remove(0);
    command(inbox, first.command)
}

fn addition(outcome: AdditionOutcome) -> InboxInput {
    InboxInput::Addition {
        workspace: "platform/0.19/links".parse().unwrap(),
        repository: "example.com/acme/widgets".parse().unwrap(),
        outcome,
    }
}

fn lines_of_links(inbox: &InboxState) -> Vec<String> {
    let links = tiles(inbox.view()).find(|tile| tile.title == "links");
    let lines = links.expect("the workspace").lines.iter();
    lines.map(|line| line.title.clone()).collect()
}

fn state_links(inbox: &mut InboxState, revision: u64, links: Row) -> Vec<InboxEvent> {
    let platform = group("project:platform", "platform", vec![links]);
    let changed = group_changed(revision, platform);
    inbox.handle(InboxInput::Review(changed), morning())
}

#[test]
fn a_repository_is_offered_to_the_open_workspace_that_can_take_it_and_to_no_other() {
    let mut inbox = holding(vec![group(
        "project:platform",
        "platform",
        vec![
            links_that_can_take(&["tools", "widgets"]),
            Row {
                full_title: Some("platform/other".to_owned()),
                changed_at: None,
                ..row("other")
            },
        ],
    )]);
    command(&mut inbox, select("links"));
    let offers = additions(&inbox);
    assert_eq!(titles(&offers), ["Add tools", "Add widgets"]);
    assert_eq!(offers[0].beside, "to links");
    let of_the_plus = inbox.offers(&Page::NEW_TAB, morning());
    assert_eq!(titles(&of_the_plus), ["Add tools", "Add widgets"]);
    assert!(
        of_the_plus
            .iter()
            .all(|it| it.beside.is_empty() && it.kind.is_none())
    );

    command(&mut inbox, select("other"));
    assert_eq!(additions(&inbox), []);
    assert_eq!(inbox.offers(&Page::NEW_TAB, morning()), []);
}

#[test]
fn two_repositories_of_one_name_are_offered_with_their_owner() {
    let mut links = links_that_can_take(&["widgets"]);
    links
        .can_join
        .push("example.com/other/widgets".parse().unwrap());
    let inbox = holding_links(links);

    assert_eq!(
        titles(&additions(&inbox)),
        ["Add acme/widgets", "Add other/widgets"]
    );
}

#[test]
fn a_repository_that_i_add_has_a_line_at_once_and_is_asked_for_once() {
    let mut inbox = holding_links(links_that_can_take(&["widgets"]));
    let twice = additions(&inbox).remove(0).command;

    assert_eq!(
        add_the_first(&mut inbox),
        [InboxEvent::RepositoryChosen {
            workspace: "platform/0.19/links".parse().unwrap(),
            repository: "example.com/acme/widgets".parse().unwrap(),
        }]
    );
    assert_eq!(
        lines_of_links(&inbox),
        ["Links name the version", "widgets, being added"]
    );
    assert_eq!(additions(&inbox), []);
    assert_eq!(command(&mut inbox, twice), []);

    // The daemon answers before the inbox says that it is there.
    assert_eq!(
        inbox.handle(addition(AdditionOutcome::Added), morning()),
        []
    );
    assert_eq!(additions(&inbox), []);
    let widgets = repository_of_links("widgets", None, None);
    let both = links(vec![repository_of_links("gizmos", Some(20), READ), widgets]);
    state_links(&mut inbox, SECOND_REVISION, both);
    let widgets = format!("widgets, {}", words::WITHOUT_PULL_REQUEST);
    assert_eq!(
        lines_of_links(&inbox),
        ["Links name the version", widgets.as_str()]
    );
}

#[test]
fn a_workspace_with_no_pull_request_shows_its_branch_and_only_the_repository_that_joins() {
    let gizmos = || repository_of_links("gizmos", None, READ);
    let widgets = |badges: &[&str]| Row {
        badges: badges.iter().map(|it| (*it).to_owned()).collect(),
        ..repository_of_links("widgets", None, None)
    };
    let mut before = links_that_can_take(&["widgets"]);
    before.children = vec![gizmos()];
    let mut inbox = holding_links(before);
    let branch = |inbox: &InboxState| {
        let links = tiles(inbox.view()).find(|tile| tile.title == "links");
        links.expect("the workspace").branch.clone()
    };
    let fix_links = Some("fix/links".to_owned());

    add_the_first(&mut inbox);
    assert_eq!(lines_of_links(&inbox), ["widgets, being added"]);
    assert_eq!(branch(&inbox), fix_links);

    let joins = links(vec![gizmos(), widgets(&["being made"])]);
    state_links(&mut inbox, SECOND_REVISION, joins);
    assert_eq!(lines_of_links(&inbox), ["widgets, being made"]);
    assert_eq!(branch(&inbox), fix_links);

    let both = links(vec![gizmos(), widgets(&[])]);
    state_links(&mut inbox, THIRD_REVISION, both);
    assert_eq!(lines_of_links(&inbox), [""; 0]);
    assert_eq!(branch(&inbox), fix_links);
}

#[test]
fn a_repository_that_was_not_added_is_said_in_the_words_of_the_daemon_and_offered_again() {
    let mut inbox = holding_links(links_that_can_take(&["widgets"]));
    add_the_first(&mut inbox);
    let reason = "the branch `fix/links` is checked out at `/work/widgets`".to_owned();
    let refused = AdditionOutcome::Refused {
        reason: reason.clone(),
    };

    let toast = said(inbox.handle(addition(refused), morning()));
    assert_eq!(toast.title, "widgets was not added to platform/0.19/links");
    assert_eq!(toast.reason, reason);
    assert_eq!(lines_of_links(&inbox), ["Links name the version"]);

    let again = add_the_first(&mut inbox);
    assert_eq!(again[0], InboxEvent::Unsay(toast.about));
    assert!(matches!(again[1], InboxEvent::RepositoryChosen { .. }));
}

#[test]
fn that_nobody_knows_whether_a_repository_was_added_is_over_once_it_is_there() {
    let mut inbox = holding_links(links_that_can_take(&["widgets"]));
    add_the_first(&mut inbox);
    let not_known = AdditionOutcome::NotKnown {
        reason: "the daemon gave no answer".to_owned(),
    };
    let toast = said(inbox.handle(addition(not_known), morning()));
    let title = "It is not known whether widgets was added to platform/0.19/links";
    assert_eq!(toast.title, title);
    let about = toast.about;
    let with_widgets = |badges: &[&str]| {
        let widgets = Row {
            badges: badges.iter().map(|it| (*it).to_owned()).collect(),
            ..repository_of_links("widgets", None, None)
        };
        links(vec![repository_of_links("gizmos", Some(20), READ), widgets])
    };

    // What was cut off is not there yet, and the line says so.
    let events = state_links(&mut inbox, SECOND_REVISION, with_widgets(&["not finished"]));
    assert!(!events.contains(&InboxEvent::Unsay(about.clone())));
    assert_eq!(
        lines_of_links(&inbox),
        ["Links name the version", "widgets, not finished"]
    );

    let events = state_links(&mut inbox, THIRD_REVISION, with_widgets(&[]));
    assert!(events.contains(&InboxEvent::Unsay(about)));
}

#[test]
fn that_nobody_knows_whether_a_repository_was_added_is_over_once_its_workspace_is_gone() {
    let reason = || "the daemon gave no answer".to_owned();
    for (outcome, is_over) in [
        (AdditionOutcome::NotKnown { reason: reason() }, true),
        (AdditionOutcome::Refused { reason: reason() }, false),
    ] {
        let mut inbox = holding_links(links_that_can_take(&["widgets"]));
        add_the_first(&mut inbox);
        let toast = said(inbox.handle(addition(outcome), morning()));
        let unsay = InboxEvent::Unsay(toast.about);

        let events = its_row_goes(&mut inbox, &unsay);

        assert_eq!(events.contains(&unsay), is_over);
        assert_eq!(inbox.wakes_at(), None);
    }
}

const OTHER_PROJECT_GROUP: &str = "project:notes";

fn within(projects: &[&str]) -> InboxInput {
    let projects = projects.iter().map(|it| it.parse().unwrap());
    InboxInput::ListWithin(Within::Projects(projects.collect()))
}

fn unread(id: &str) -> Row {
    Row {
        state: Some(ReadState::Unread {
            new: Some(NEW_COMMITS),
        }),
        ..row(id)
    }
}

/// Two projects, one of them with something unread, a project with nothing, and a worktree in none.
fn two_projects() -> InboxState {
    holding(vec![
        group(OTHER_PROJECT_GROUP, "notes", vec![row("ideas")]),
        group(PROJECT_GROUP, "platform", vec![row("one"), unread("two")]),
        group("project:empty", "empty", Vec::new()),
        group(OUTSIDE_GROUP, "/work", vec![unread("loose")]),
    ])
}

#[test]
fn a_list_within_some_projects_has_those_alone_with_what_needs_me_in_them() {
    let mut inbox = two_projects();
    assert_eq!(inbox.view().need_me, 2);
    let went = inbox.handle(within(&["notes"]), morning());
    assert_eq!(listed(inbox.view()), ["ideas"]);
    assert_eq!(went, [], "the selected tile is still listed");
    assert_eq!(inbox.view().need_me, 0);
    let waiting = &inbox.view().waiting;
    assert_eq!(waiting.everywhere, 2);
    let in_projects = BTreeMap::from([("platform".parse().unwrap(), 1)]);
    assert_eq!(waiting.in_projects, in_projects);

    let to = inbox.handle(within(&["platform"]), morning());
    assert_eq!(listed(inbox.view()), ["one", "two"]);
    assert_eq!(inbox.view().need_me, 1);
    assert_eq!(
        to,
        [
            InboxEvent::ShowSelected,
            selected_row("one", SelectedBy::Itself)
        ]
    );
    let query = "ideas".to_owned();
    command(&mut inbox, InboxCommand::Search { query });
    assert_eq!(listed(inbox.view()), [""; 0]);
    assert_eq!(
        inbox.view().waiting.everywhere,
        2,
        "a search changes nothing of what needs me"
    );
}

#[test]
fn projects_with_no_workspace_have_their_headings_and_no_project_at_all_says_so() {
    let mut inbox = two_projects();
    inbox.handle(within(&["empty"]), morning());
    let ids: Vec<_> = inbox.view().groups.iter().map(|it| &it.id).collect();
    assert_eq!(ids, ["project:empty"]);
    assert_eq!(selected(inbox.view()), None);
    let filter = Filter::Inbox;
    command(&mut inbox, InboxCommand::Show { filter });
    assert_eq!(inbox.view().empty, Some(Empty::NothingNeedsMe));

    let filter = Filter::All;
    command(&mut inbox, InboxCommand::Show { filter });
    inbox.handle(within(&[]), morning());
    assert_eq!(inbox.view().empty, Some(Empty::NothingHere));
}

#[test]
fn going_to_a_tile_outside_the_projects_of_the_list_says_which_project_it_is_of() {
    let mut inbox = two_projects();
    inbox.handle(within(&["notes"]), morning());
    let everything = inbox.offers(&Page::EVERYTHING, morning());
    assert!(
        everything.iter().any(|it| it.id == "two"),
        "the palette has every workspace"
    );

    for (id, project) in [("two", Some("platform")), ("loose", None)] {
        inbox.handle(within(&["notes"]), morning());
        let row = RowId::new(id);
        let went = command(&mut inbox, InboxCommand::GoTo { row });
        let project = project.map(|it| it.parse().unwrap());
        assert_eq!(went[0], InboxEvent::WentOutside { project });
        assert_eq!(selected(inbox.view()), Some(id));
    }
    let row = RowId::new("one");
    let went = command(&mut inbox, InboxCommand::GoTo { row });
    let is_outside = |it: &InboxEvent| matches!(it, InboxEvent::WentOutside { .. });
    assert!(!went.iter().any(is_outside));
}

/// Claude, which is in `status` since the morning.
fn claude(status: AgentState) -> Agent {
    Agent {
        cli: AgentCli::Claude,
        status,
        since: morning(),
    }
}

const ASKED: AgentState = AgentState::Blocked {
    on: Some(BlockedOn::Question),
};
const NOT_ALLOWED: AgentState = AgentState::Blocked {
    on: Some(BlockedOn::Permission),
};

/// `row` with a session of its own, called as the row is.
fn at_work(row: Row) -> Row {
    let id = SessionId::from(row.id.as_str());
    with(row, Attachment::Session { id, name: None })
}

/// The sessions of the rows that are named, each with an agent in its state.
fn doing(revision: u64, agents: &[(&str, AgentState)]) -> InboxInput {
    let said = agents.iter().map(|(row, status)| Session {
        agent: Some(claude(*status)),
        ..session(row, "claude", None)
    });
    InboxInput::Sessions(sessions(run(), revision, said.collect()))
}

/// A window on workspaces that are each called as what the agent in it does, the newest first.
fn at_work_in_every_way() -> InboxState {
    let names = [
        "quiet", "idle", "failed", "works", "done", "asked", "blocked",
    ];
    let rows = names.iter().zip(0..);
    let rows = rows.map(|(name, days)| at_work(aged(name, days, READ)));
    let mut inbox = holding(vec![group(WIDGETS_GROUP, "widgets", rows.collect())]);
    let agents = [
        ("idle", AgentState::Idle),
        ("failed", AgentState::Error),
        ("works", AgentState::Working),
        ("done", AgentState::Done),
        ("asked", ASKED),
        ("blocked", NOT_ALLOWED),
    ];
    inbox.handle(doing(FIRST_REVISION, &agents), morning());
    inbox
}

#[test]
fn a_workspace_has_the_sign_of_the_session_that_needs_me_most() {
    let session_of = |id: &str| Attachment::Session {
        id: SessionId::from(id),
        name: None,
    };
    let three = with(
        with(at_work(row("one")), session_of("two")),
        session_of("three"),
    );
    let mut inbox = holding(vec![group(WIDGETS_GROUP, "widgets", vec![three])]);
    let mut sign = |revision, agents: &[(&str, AgentState)]| {
        inbox.handle(doing(revision, agents), morning());
        tiles(inbox.view()).next().and_then(|tile| tile.sign)
    };
    let (works, done) = (("one", AgentState::Working), ("two", AgentState::Done));

    assert_eq!(sign(1, &[("one", AgentState::Idle)]), None);
    assert_eq!(sign(2, &[works]), Some(Sign::Works));
    assert_eq!(sign(3, &[works, done]), Some(Sign::Done));
    let failed = ("three", AgentState::Error);
    assert_eq!(sign(4, &[works, done, failed]), Some(Sign::Failed));
    assert_eq!(sign(5, &[works, ("two", ASKED), failed]), Some(Sign::Waits));
    let all = [("one", ASKED), done, ("three", NOT_ALLOWED)];
    assert_eq!(sign(6, &all), Some(Sign::Blocked));

    inbox.handle(InboxInput::SessionsEnded, morning());
    let tile = tiles(inbox.view()).next().expect("a tile");
    assert_eq!(tile.sign, None, "nobody says it any more");
    assert!(inbox.view().agents.is_empty());
}

#[test]
fn a_session_says_what_its_agent_does_and_a_shell_only_that_it_does_not_run() {
    let says = |status| words::stands(Some(claude(status)), TerminalState::Live);
    assert_eq!(says(AgentState::Idle), None);
    assert_eq!(says(AgentState::Working), Some("works"));
    assert_eq!(says(AgentState::Done), Some("done"));
    assert_eq!(says(ASKED), Some("waits for you"));
    assert_eq!(says(NOT_ALLOWED), Some("blocked"));
    assert_eq!(says(AgentState::Blocked { on: None }), Some("blocked"));
    assert_eq!(says(AgentState::Error), Some("failed"));

    let exited = words::stands(Some(claude(AgentState::Done)), TerminalState::Down);
    assert_eq!(exited, Some("done"), "I did not look yet");
    let looked = words::stands(Some(claude(AgentState::Idle)), TerminalState::Down);
    assert_eq!(looked, Some("stopped"));
    assert_eq!(words::stands(None, TerminalState::Live), None);
    assert_eq!(words::stands(None, TerminalState::Down), Some("stopped"));

    let inbox = at_work_in_every_way();
    let offers = places(&inbox, "Sessions");
    let of = |workspace: &str| {
        let beside = format!("in {workspace}");
        let offer = offers.iter().find(|offer| offer.beside == beside);
        offer.map(|offer| (offer.symbol, offer.right.as_str()))
    };
    assert_eq!(of("asked"), Some((Some(Symbol::Claude), "waits for you")));
    assert_eq!(of("quiet"), Some((Some(Symbol::Session), "")));
}

#[test]
fn what_needs_me_comes_first_then_what_is_done_then_what_works_and_then_the_newest() {
    let mut inbox = at_work_in_every_way();

    let in_order = [
        "failed", "asked", "blocked", "done", "works", "quiet", "idle",
    ];
    assert_eq!(listed(inbox.view()), in_order);

    inbox.handle(InboxInput::SessionsEnded, morning());
    assert_eq!(listed(inbox.view()), in_order, "it may be back in a moment");
}

/// What the agents gave the items: the order of the list, and how many need me.
fn by_the_agents(inbox: &InboxState) -> (Vec<&str>, usize) {
    (listed(inbox.view()), inbox.view().need_me)
}

const BY_THE_NEWEST: [&str; 7] = [
    "quiet", "idle", "failed", "works", "done", "asked", "blocked",
];

#[test]
fn what_the_agents_did_is_dropped_when_the_sessions_stay_away_and_not_when_they_are_back() {
    let mut inbox = at_work_in_every_way();
    let (in_order, _) = by_the_agents(&inbox);
    let in_order: Vec<String> = in_order.into_iter().map(str::to_owned).collect();

    inbox.handle(InboxInput::SessionsEnded, morning());
    let dropped_at = inbox.wakes_at().expect("they do not hold for ever");
    let just_before = dropped_at - chrono::TimeDelta::milliseconds(1);
    inbox.handle(InboxInput::SessionsEnded, just_before);
    assert_eq!(inbox.wakes_at(), Some(dropped_at), "it ended once");
    inbox.handle(InboxInput::TimePassed, just_before);
    let (listed_now, need_me) = by_the_agents(&inbox);
    assert_eq!(
        (listed_now, need_me),
        (in_order.iter().map(String::as_str).collect(), 3)
    );

    let agents = [("asked", ASKED), ("blocked", NOT_ALLOWED)];
    inbox.handle(doing(SECOND_REVISION, &agents), just_before);
    assert_eq!(inbox.wakes_at(), None);
    inbox.handle(InboxInput::TimePassed, dropped_at);
    assert_eq!(by_the_agents(&inbox).1, 2, "they were back before");

    inbox.handle(InboxInput::SessionsEnded, dropped_at);
    let dropped_at = inbox.wakes_at().expect("they do not hold for ever");
    inbox.handle(InboxInput::TimePassed, dropped_at);
    assert_eq!(by_the_agents(&inbox), (BY_THE_NEWEST.to_vec(), 0));
    assert_eq!(inbox.view().waiting.everywhere, 0);
    assert_eq!(inbox.wakes_at(), None);

    command(&mut inbox, toggle(&[]));
    let has_a_dot = headings(inbox.view()).any(|heading| heading.dot.is_some());
    assert!(!has_a_dot, "nobody says that one needs me");
}

#[test]
fn what_the_agents_did_is_dropped_at_once_when_the_daemon_does_not_serve_the_sessions() {
    let mut inbox = at_work_in_every_way();
    inbox.handle(InboxInput::SessionsNotServed, morning());
    assert_eq!(by_the_agents(&inbox), (BY_THE_NEWEST.to_vec(), 0));

    let mut inbox = at_work_in_every_way();
    inbox.handle(InboxInput::SessionsEnded, morning());
    inbox.handle(InboxInput::SessionsNotServed, morning());
    assert_eq!(by_the_agents(&inbox), (BY_THE_NEWEST.to_vec(), 0));
    assert_eq!(inbox.wakes_at(), None);
}

#[test]
fn the_line_of_a_session_says_first_that_its_directory_is_gone() {
    let stands = |agent: Option<AgentState>, state| {
        let mut inbox = holding(vec![group(
            WIDGETS_GROUP,
            "widgets",
            vec![at_work(row("one"))],
        )]);
        let said = Session {
            agent: agent.map(claude),
            state,
            ..session("one", "claude", None)
        };
        let message = sessions(run(), FIRST_REVISION, vec![said]);
        inbox.handle(InboxInput::Sessions(message), morning());
        let tile = tiles(inbox.view()).next().expect("a tile");
        let stands = tile.sessions[0].stands.expect("somebody says it");
        (stands.says, stands.tone, stands.since.is_some())
    };
    let every_agent = [
        None,
        Some(AgentState::Idle),
        Some(AgentState::Done),
        Some(AgentState::Error),
        Some(NOT_ALLOWED),
    ];
    for agent in every_agent {
        let gone = (Some("directory gone"), Tone::Lost, false);
        assert_eq!(stands(agent, TerminalState::Gone), gone);
        let out_of_reach = (Some("out of reach"), Tone::Lost, false);
        assert_eq!(stands(agent, TerminalState::Unreachable), out_of_reach);
    }

    let live = |agent| stands(agent, TerminalState::Live);
    let with_sign = |says, sign| (Some(says), Tone::Sign(sign), true);
    assert_eq!(
        live(Some(AgentState::Working)),
        with_sign("works", Sign::Works)
    );
    assert_eq!(live(Some(AgentState::Done)), with_sign("done", Sign::Done));
    assert_eq!(live(Some(ASKED)), with_sign("waits for you", Sign::Waits));
    assert_eq!(live(Some(NOT_ALLOWED)), with_sign("blocked", Sign::Blocked));
    let failed = with_sign("failed", Sign::Failed);
    assert_eq!(live(Some(AgentState::Error)), failed);
    assert_eq!(live(Some(AgentState::Idle)), (None, Tone::Quiet, true));
    assert_eq!(live(None), (None, Tone::Quiet, true));

    let stopped = (Some("stopped"), Tone::Quiet, false);
    assert_eq!(stands(None, TerminalState::Down), stopped);
    assert_eq!(stands(Some(AgentState::Idle), TerminalState::Down), stopped);
}

#[test]
fn a_session_that_cannot_go_on_without_me_is_in_the_inbox_whatever_display_options_leave_out() {
    let mut inbox = at_work_in_every_way();
    command(
        &mut inbox,
        InboxCommand::ChangeIn {
            changed_in: ChangedIn::LastDay,
        },
    );
    let show = Show::WithPullRequest;
    command(&mut inbox, InboxCommand::ShowItems { show });
    assert_eq!(listed(inbox.view()), ["failed", "asked", "blocked"]);

    let filter = Filter::Inbox;
    let show = Show::Everything;
    command(&mut inbox, InboxCommand::ShowItems { show });
    command(&mut inbox, select("quiet"));
    command(&mut inbox, InboxCommand::Show { filter });
    assert_eq!(
        listed(inbox.view()),
        ["failed", "asked", "blocked", "quiet"]
    );
    assert_eq!(inbox.view().need_me, 3, "the last one is only selected");
    assert_eq!(inbox.view().waiting.everywhere, 3);

    command(&mut inbox, toggle(&[]));
    let has_a_dot = headings(inbox.view()).any(|heading| heading.dot.is_some());
    assert!(has_a_dot, "one under it needs me");
}

#[test]
fn a_workspace_that_i_looked_at_moves_with_a_message_once_i_left_it_and_never_under_a_key() {
    let rows = vec![
        at_work(aged("new", 0, READ)),
        at_work(aged("done", 2, READ)),
        at_work(aged("old", 3, READ)),
    ];
    let mut inbox = holding(vec![group(WIDGETS_GROUP, "widgets", rows)]);
    inbox.handle(
        doing(FIRST_REVISION, &[("done", AgentState::Done)]),
        morning(),
    );
    let first = ["done", "new", "old"];
    assert_eq!(listed(inbox.view()), first);

    command(&mut inbox, select("done"));
    let looked = [("done", AgentState::Idle)];
    inbox.handle(doing(SECOND_REVISION, &looked), morning());
    let tile = tiles(inbox.view()).next().expect("a tile");
    assert_eq!((tile.title.as_str(), tile.sign), ("done", None));

    command(&mut inbox, select("new"));
    assert_eq!(listed(inbox.view()), first);
    inbox.handle(doing(THIRD_REVISION, &looked), morning());
    assert_eq!(listed(inbox.view()), ["new", "done", "old"]);

    command(&mut inbox, select("done"));
    let works = [("done", AgentState::Working)];
    inbox.handle(doing(FOURTH_REVISION, &works), morning());
    assert_eq!(listed(inbox.view()), ["done", "new", "old"], "it does more");
}

#[test]
fn a_workspace_whose_agent_failed_needs_me_until_i_looked_and_stays_where_i_am() {
    let rows = vec![
        at_work(aged("new", 0, READ)),
        at_work(aged("failed", 2, READ)),
        at_work(aged("old", 3, READ)),
    ];
    let mut inbox = holding(vec![group(WIDGETS_GROUP, "widgets", rows)]);
    let failed = [("failed", AgentState::Error)];
    inbox.handle(doing(FIRST_REVISION, &failed), morning());
    let first = ["failed", "new", "old"];
    assert_eq!(by_the_agents(&inbox), (first.to_vec(), 1));

    command(&mut inbox, select("failed"));
    let looked = [("failed", AgentState::Idle)];
    inbox.handle(doing(SECOND_REVISION, &looked), morning());
    assert_eq!(by_the_agents(&inbox), (first.to_vec(), 0));
    let tile = tiles(inbox.view()).next().expect("a tile");
    assert_eq!(tile.sign, None);

    command(&mut inbox, select("new"));
    inbox.handle(doing(THIRD_REVISION, &looked), morning());
    assert_eq!(listed(inbox.view()), ["new", "failed", "old"]);
}

fn holding_links_with_a_session() -> InboxState {
    holding_links(links_that_can_take(&[]))
}

/// Presses `key` in the question, which has to have it.
fn press(inbox: &mut InboxState, key: &str) -> Vec<InboxEvent> {
    let does = inbox.command_for(key, Focus::Menu);
    command(inbox, does.expect("the question has the key"))
}

fn ask_to(inbox: &mut InboxState, end: WorkspaceEnd) -> Vec<InboxEvent> {
    command(inbox, InboxCommand::AskToEnd { end })
}

/// The answer that Enter chooses.
fn answer_i_am_at(inbox: &InboxState) -> Answer {
    let question = inbox.question().expect("it is open");
    question.answers[question.at].answer
}

/// The question starts at its first line, wherever the last one was scrolled to.
fn at_its_top() -> InboxEvent {
    InboxEvent::QuestionScrolled(Toward::Top)
}

fn opened() -> [InboxEvent; 2] {
    [InboxEvent::QuestionOpened, at_its_top()]
}

fn came_of_ending(inbox: &mut InboxState, outcome: EndOutcome) -> Vec<InboxEvent> {
    let workspace = "platform/0.19/links".parse().unwrap();
    let ended = InboxInput::WorkspaceEnded { workspace, outcome };
    inbox.handle(ended, morning())
}

fn end_chosen(end: WorkspaceEnd, consent: Consent) -> InboxEvent {
    InboxEvent::EndChosen {
        workspace: "platform/0.19/links".parse().unwrap(),
        end,
        consent,
    }
}

fn work_of(uncommitted: usize) -> ToGiveUp {
    ToGiveUp {
        work: vec![WorkToLose {
            path: "/work/platform/0.19/links/gizmos".into(),
            uncommitted,
            unpushed: 1,
            only_tagged: 0,
            merged: None,
        }],
        ..ToGiveUp::default()
    }
}

fn holds(uncommitted: usize) -> EndOutcome {
    holds_these(work_of(uncommitted))
}

/// That it holds `to_give_up`, and that no earlier end of it is unfinished.
fn holds_these(to_give_up: ToGiveUp) -> EndOutcome {
    EndOutcome::Holds {
        to_give_up: Box::new(to_give_up),
        unfinished: None,
    }
}

fn ended() -> EndOutcome {
    EndOutcome::Ended {
        left: None,
        nothing_at: Vec::new(),
        files_at: Vec::new(),
    }
}

#[test]
fn enter_in_the_question_whether_a_workspace_ends_keeps_it() {
    for end in [WorkspaceEnd::Archive, WorkspaceEnd::Remove] {
        let mut inbox = holding_links_with_a_session();

        assert_eq!(ask_to(&mut inbox, end), opened());
        let question = inbox.question().expect("it is open");
        assert_eq!(question.sessions.len(), 1, "what ends with it is named");
        assert_eq!(question.sessions[0].session.name, "claude");

        assert_eq!(press(&mut inbox, "enter"), [InboxEvent::QuestionClosed]);
        assert_eq!(inbox.question(), None);
    }
}

#[test]
fn a_workspace_with_nothing_to_lose_ends_after_one_yes() {
    let mut inbox = holding_links_with_a_session();
    ask_to(&mut inbox, WorkspaceEnd::Archive);
    press(&mut inbox, "right");

    let chosen = end_chosen(WorkspaceEnd::Archive, Consent::default());
    assert_eq!(press(&mut inbox, "enter"), [chosen]);
    assert_eq!(ask_to(&mut inbox, WorkspaceEnd::Remove), [], "it ends");

    assert_eq!(
        came_of_ending(&mut inbox, ended()),
        [InboxEvent::QuestionClosed]
    );
}

#[test]
fn what_would_be_lost_is_listed_and_goes_only_after_a_second_yes_that_looks_again() {
    let end = WorkspaceEnd::Remove;
    let mut inbox = holding_links_with_a_session();
    ask_to(&mut inbox, end);
    press(&mut inbox, "tab");
    press(&mut inbox, "enter");

    assert_eq!(came_of_ending(&mut inbox, holds(2)), [at_its_top()]);
    assert_eq!(answer_i_am_at(&inbox), Answer::Close);
    let held = inbox.question().expect("it is open").holds;
    assert_eq!(held[0].path, "/work/platform/0.19/links/gizmos");
    assert_eq!(
        held[0].what,
        "2 files not committed · 1 commit on no remote"
    );

    // Something may have come while I read that.
    let looks_again = end_chosen(end, Consent::default());
    press(&mut inbox, "right");
    assert_eq!(press(&mut inbox, "enter"), [looks_again]);
    assert_eq!(came_of_ending(&mut inbox, holds(3)), [at_its_top()]);
    assert_eq!(answer_i_am_at(&inbox), Answer::Close, "I am asked again");

    press(&mut inbox, "right");
    press(&mut inbox, "enter");
    let agreed = end_chosen(end, work_of(3).consent());
    assert_eq!(came_of_ending(&mut inbox, holds(3)), [agreed]);
    assert_eq!(
        came_of_ending(&mut inbox, ended()),
        [InboxEvent::QuestionClosed]
    );
}

/// Asks to remove `links`, and says yes to it.
fn agreed_to_remove(inbox: &mut InboxState) {
    ask_to(inbox, WorkspaceEnd::Remove);
    press(inbox, "tab");
    press(inbox, "enter");
}

/// `work`, and a commit in another repository below it.
fn and_another_repository(work: ToGiveUp) -> EndOutcome {
    let nested = NestedRepository {
        path: "/work/platform/0.19/links/gizmos/vendored".into(),
        work: NestedWork::Read {
            uncommitted: 0,
            unpushed: 1,
            only_tagged: 0,
        },
    };
    holds_these(ToGiveUp {
        nested: vec![nested],
        ..work
    })
}

#[test]
fn what_came_since_i_agreed_is_said_and_marked_and_stands_first() {
    let mut inbox = holding_links_with_a_session();
    agreed_to_remove(&mut inbox);
    came_of_ending(&mut inbox, holds(2));
    let asked = inbox.question().expect("it asks what may be lost");
    assert_eq!(
        asked.loses.as_deref(),
        Some("What would be lost, at 1 path")
    );
    assert_eq!(asked.answers[1].title, "Remove and lose this");
    assert_eq!(asked.holds[0].came, Came::Before);

    press(&mut inbox, "tab");
    press(&mut inbox, "enter");
    came_of_ending(&mut inbox, and_another_repository(work_of(2)));

    let again = inbox.question().expect("it asks once more");
    assert_ne!(again.says, asked.says);
    assert!(again.says[0].starts_with("More came since you agreed"));
    assert_eq!(
        again.loses.as_deref(),
        Some("What would be lost, at 2 paths, 1 new")
    );
    assert_eq!(again.answers[1].title, "Remove and lose all 2");
    let held = again.holds.iter().map(|it| (it.path.as_str(), it.came));
    assert_eq!(
        held.collect::<Vec<_>>(),
        [
            ("/work/platform/0.19/links/gizmos/vendored", Came::Since),
            ("/work/platform/0.19/links/gizmos", Came::Before),
        ]
    );
}

#[test]
fn what_comes_after_hq_sent_my_consent_is_marked_too() {
    let mut inbox = holding_links_with_a_session();
    agreed_to_remove(&mut inbox);
    came_of_ending(&mut inbox, holds(2));
    press(&mut inbox, "tab");
    press(&mut inbox, "enter");
    let consent = end_chosen(WorkspaceEnd::Remove, work_of(2).consent());
    assert_eq!(came_of_ending(&mut inbox, holds(2)), [consent]);

    came_of_ending(&mut inbox, and_another_repository(work_of(2)));

    let question = inbox.question().expect("it asks once more");
    assert_eq!(question.holds[0].came, Came::Since);
    assert_eq!(question.holds[1].came, Came::Before);
}

#[test]
fn a_worktree_that_is_gone_halfway_through_the_end_is_something_that_changed_and_not_more() {
    let gone = |paths: &[&str]| {
        let not_found = paths.iter().map(|path| Unknown {
            path: path.into(),
            reason: "nothing is there".to_owned(),
        });
        holds_these(ToGiveUp {
            not_found: not_found.collect(),
            ..ToGiveUp::default()
        })
    };
    let (gizmos, widgets) = (
        "/work/platform/0.19/links/gizmos",
        "/work/platform/0.19/links/widgets",
    );
    let mut inbox = holding_links_with_a_session();
    agreed_to_remove(&mut inbox);
    came_of_ending(&mut inbox, gone(&[gizmos]));
    press(&mut inbox, "tab");
    press(&mut inbox, "enter");
    let sent = came_of_ending(&mut inbox, gone(&[gizmos]));
    assert!(matches!(sent.as_slice(), [InboxEvent::EndChosen { .. }]));

    came_of_ending(&mut inbox, gone(&[gizmos, widgets]));

    let question = inbox.question().expect("it asks once more");
    assert!(question.says[0].starts_with("Something changed since you agreed"));
    assert!(question.says.iter().all(|it| !it.contains("More came")));
    let held = question.holds.iter().map(|it| (it.path.as_str(), it.came));
    assert_eq!(
        held.collect::<Vec<_>>(),
        [(widgets, Came::Since), (gizmos, Came::Before)]
    );
    assert_eq!(answer_i_am_at(&inbox), Answer::Close);
}

#[test]
fn a_worktree_that_i_agreed_to_lose_and_that_is_gone_is_new_because_i_did_not_agree_to_forget_it() {
    let mut inbox = holding_links_with_a_session();
    agreed_to_remove(&mut inbox);
    came_of_ending(&mut inbox, holds(2));
    press(&mut inbox, "tab");
    press(&mut inbox, "enter");
    came_of_ending(&mut inbox, holds(2));

    let not_found = vec![Unknown {
        path: "/work/platform/0.19/links/gizmos".into(),
        reason: "nothing is there".to_owned(),
    }];
    let only_gone = ToGiveUp {
        not_found,
        ..ToGiveUp::default()
    };
    came_of_ending(&mut inbox, holds_these(only_gone));

    let question = inbox.question().expect("it asks once more");
    assert!(question.says[0].starts_with("Something changed since you agreed"));
    assert_eq!(question.holds.len(), 1);
    assert_eq!(question.holds[0].came, Came::Since);
}

#[test]
fn a_worktree_that_was_not_found_is_forgotten_and_nothing_is_said_to_be_lost() {
    let not_found = || {
        holds_these(ToGiveUp {
            not_found: vec![Unknown {
                path: "/work/platform/0.19/links/gizmos".into(),
                reason: "nothing is there".to_owned(),
            }],
            ..ToGiveUp::default()
        })
    };
    let mut inbox = holding_links_with_a_session();
    agreed_to_remove(&mut inbox);
    came_of_ending(&mut inbox, not_found());

    let question = inbox.question().expect("it asks");
    assert_eq!(question.asks, "Remove platform/0.19/links all the same?");
    assert_eq!(question.says[0], "It did not end yet.");
    assert_eq!(
        question.loses.as_deref(),
        Some("What Komrade forgets, at 1 path")
    );
    assert_eq!(
        question.holds[0].what,
        "Was not found, and is forgotten: nothing is there"
    );
    assert_eq!(question.answers[1].title, "Remove all the same");

    let mut inbox = holding_links_with_a_session();
    agreed_to_remove(&mut inbox);
    press(&mut inbox, "escape");
    let toast = said(came_of_ending(&mut inbox, not_found()));
    assert_eq!(
        toast.reason,
        "A worktree in it was not found. Ask for it again to see more."
    );
}

#[test]
fn files_without_their_git_stay_and_the_question_says_so() {
    let mut inbox = holding_links_with_a_session();
    let gizmos = "/work/platform/0.19/links/gizmos";
    let without_git = || ToGiveUp {
        without_git: vec![gizmos.into()],
        ..ToGiveUp::default()
    };
    agreed_to_remove(&mut inbox);
    came_of_ending(&mut inbox, holds_these(without_git()));

    let question = inbox.question().expect("it asks");
    assert_eq!(question.asks, "Remove platform/0.19/links all the same?");
    assert_eq!(question.loses.as_deref(), Some("What stays, at 1 path"));
    assert_eq!(question.holds[0].path, gizmos);
    assert_eq!(
        question.holds[0].what,
        "Its .git is gone, so Komrade cannot tell what is in the files. They stay where they are, and Komrade forgets \
         them"
    );
    assert_eq!(question.answers[1].title, "Remove all the same");
    press(&mut inbox, "tab");
    press(&mut inbox, "enter");
    let consent = end_chosen(WorkspaceEnd::Remove, without_git().consent());
    let sent = came_of_ending(&mut inbox, holds_these(without_git()));
    assert_eq!(sent, [consent]);

    let stays = EndOutcome::Ended {
        left: None,
        nothing_at: Vec::new(),
        files_at: vec![gizmos.into()],
    };
    let mut events = came_of_ending(&mut inbox, stays);
    assert_eq!(events.remove(0), InboxEvent::QuestionClosed);
    let says = format!("The files at {gizmos} stay: their .git was gone.");
    assert_eq!(said(events).reason, says);
}

#[test]
fn the_arrows_scroll_the_question_and_leave_the_answer_i_am_at() {
    let mut inbox = holding_links_with_a_session();
    ask_to(&mut inbox, WorkspaceEnd::Remove);

    for (key, toward) in [("down", Toward::Down), ("up", Toward::Up)] {
        let scrolled = InboxEvent::QuestionScrolled(toward);
        assert_eq!(press(&mut inbox, key), [scrolled]);
        assert_eq!(answer_i_am_at(&inbox), Answer::Close);
    }
}

/// The sessions that are named, each in a terminal below its workspace.
fn there(ids: &[&str]) -> Vec<SessionThere> {
    let ids = ids.iter().map(|id| SessionThere {
        id: SessionId::from(*id),
        terminal: format!("platform/0_19/links/{id}"),
    });
    ids.collect()
}

fn agents(working: &[&str], may_work: &[&str]) -> ToGiveUp {
    ToGiveUp {
        working: there(working),
        may_work: there(may_work),
        ..ToGiveUp::default()
    }
}

/// The question that is open once I said yes and the daemon `holds` the workspace back.
fn held_back(inbox: &mut InboxState, end: WorkspaceEnd, holds: ToGiveUp) -> QuestionView {
    ask_to(inbox, end);
    press(inbox, "right");
    press(inbox, "enter");
    let holds = holds_these(holds);
    assert_eq!(
        came_of_ending(inbox, holds),
        [InboxEvent::QuestionScrolled(Toward::Top)]
    );
    inbox.question().expect("it is open")
}

#[test]
fn an_agent_that_works_is_asked_about_and_nothing_speaks_of_losing() {
    for (end, asks, yes) in [
        (
            WorkspaceEnd::Archive,
            "Archive platform/0.19/links all the same?",
            "Archive all the same",
        ),
        (
            WorkspaceEnd::Remove,
            "Remove platform/0.19/links all the same?",
            "Remove all the same",
        ),
    ] {
        let mut inbox = holding_links_with_a_session();
        let said = ["one", "two"].map(|id| Session {
            agent: Some(claude(AgentState::Working)),
            ..session(id, id, None)
        });
        let said = sessions(run(), FIRST_REVISION, said.into());
        inbox.handle(InboxInput::Sessions(said), morning());

        let question = held_back(&mut inbox, end, agents(&["one", "two"], &["three"]));

        assert_eq!(question.asks, asks);
        assert_eq!(
            question.says,
            [
                "It did not end yet.",
                "Claude is still working in 2 sessions.",
                "An agent may be working in 1 session.",
            ]
        );
        assert_eq!(question.holds, []);
        assert_eq!(question.answers[1].title, yes);
        assert_eq!(answer_i_am_at(&inbox), Answer::Close);
        let listed = question.sessions.iter();
        let listed: Vec<_> = listed
            .map(|it| &it.session)
            .map(|it| (it.id.as_str(), it.stands.and_then(|stands| stands.says)))
            .filter(|(id, _)| ["one", "two", "three"].contains(id))
            .collect();
        assert_eq!(
            listed,
            [
                ("one", Some("works")),
                ("two", Some("works")),
                ("three", Some("may be working")),
            ]
        );
    }
}

#[test]
fn what_i_agreed_to_lose_goes_when_i_close_the_question_after_the_second_yes() {
    let mut inbox = holding_links_with_a_session();
    agreed_to_remove(&mut inbox);
    came_of_ending(&mut inbox, holds(2));
    press(&mut inbox, "tab");
    press(&mut inbox, "enter");
    assert_eq!(press(&mut inbox, "escape"), [InboxEvent::QuestionClosed]);

    let consent = end_chosen(WorkspaceEnd::Remove, work_of(2).consent());
    assert_eq!(came_of_ending(&mut inbox, holds(2)), [consent]);

    let toast = said(came_of_ending(&mut inbox, ended()));
    assert_eq!(toast.tone, ToastTone::Done);
    assert_eq!(toast.title, "platform/0.19/links is removed");
}

#[test]
fn work_and_agents_are_one_question_and_an_agent_that_no_stream_named_is_called_an_agent() {
    let mut inbox = holding_links_with_a_session();
    let both = ToGiveUp {
        working: there(&["one"]),
        ..work_of(2)
    };

    let question = held_back(&mut inbox, WorkspaceEnd::Remove, both);

    assert_eq!(question.asks, "Remove platform/0.19/links, and lose this?");
    assert_eq!(question.holds.len(), 1);
    let works = "An agent is still working in 1 session.";
    assert!(question.says.iter().any(|it| it == works), "{question:?}");
}

#[test]
fn i_am_asked_again_when_another_agent_works_and_agree_to_the_sessions_i_was_shown() {
    let end = WorkspaceEnd::Remove;
    let holds = |working: &[&str]| holds_these(agents(working, &[]));
    let mut inbox = holding_links_with_a_session();
    held_back(&mut inbox, end, agents(&["one"], &[]));
    press(&mut inbox, "right");
    press(&mut inbox, "enter");

    let asks = came_of_ending(&mut inbox, holds(&["one", "two"]));
    assert_eq!(asks, [InboxEvent::QuestionScrolled(Toward::Top)]);
    let again = inbox.question().expect("it asks once more");
    assert!(again.says[0].starts_with("More came since you agreed"));
    let listed = again.sessions.iter();
    let listed: Vec<_> = listed
        .map(|it| (it.session.id.as_str(), it.came))
        .filter(|(id, _)| ["one", "two"].contains(id))
        .collect();
    assert_eq!(listed, [("two", Came::Since), ("one", Came::Before)]);
    assert_eq!(answer_i_am_at(&inbox), Answer::Close, "I am asked again");

    press(&mut inbox, "right");
    press(&mut inbox, "enter");
    let consent = Consent {
        end_sessions: ["one", "two"].map(SessionId::from).into(),
        ..Consent::default()
    };
    let agreed = end_chosen(end, consent);
    assert_eq!(came_of_ending(&mut inbox, holds(&["one", "two"])), [agreed]);
}

#[test]
fn an_earlier_end_that_a_no_does_not_call_off_is_said_in_the_question_and_after_it() {
    for (unfinished, done) in [
        (WorkspaceEnd::Archive, "archived"),
        (WorkspaceEnd::Remove, "removed"),
    ] {
        let outcome = || EndOutcome::Holds {
            to_give_up: Box::new(agents(&["one"], &[])),
            unfinished: Some(unfinished),
        };
        let goes_on = format!(
            "It began to be {done} before, and that is not finished. The daemon goes on with it by itself, at \
             the latest at its next start, also when you keep it now, unless work would be lost or an agent works."
        );
        let mut inbox = holding_links_with_a_session();
        ask_to(&mut inbox, WorkspaceEnd::Remove);
        press(&mut inbox, "right");
        press(&mut inbox, "enter");
        came_of_ending(&mut inbox, outcome());
        let question = inbox.question().expect("it is open");
        assert!(question.says.contains(&goes_on), "{question:?}");

        press(&mut inbox, "right");
        press(&mut inbox, "enter");
        press(&mut inbox, "escape");
        let more = EndOutcome::Holds {
            to_give_up: Box::new(agents(&["one", "two"], &[])),
            unfinished: Some(unfinished),
        };
        let toast = said(came_of_ending(&mut inbox, more));
        assert!(toast.reason.ends_with(&goes_on), "{toast:?}");
    }
}

#[test]
fn work_that_turns_up_after_i_closed_the_question_opens_nothing_and_loses_nothing() {
    let mut inbox = holding_links_with_a_session();
    ask_to(&mut inbox, WorkspaceEnd::Remove);
    press(&mut inbox, "right");
    press(&mut inbox, "enter");
    assert_eq!(press(&mut inbox, "escape"), [InboxEvent::QuestionClosed]);

    let toast = said(came_of_ending(&mut inbox, holds(1)));

    assert_eq!(toast.title, "platform/0.19/links was not removed");
    assert_eq!(inbox.question(), None);
    assert_eq!(ask_to(&mut inbox, WorkspaceEnd::Remove), opened());
    let end = InboxCommand::InTheQuestion(QuestionCommand::ChooseAnswer(Answer::End));
    let again = command(&mut inbox, end);
    assert_eq!(again[0], InboxEvent::Unsay(toast.about));
}

#[test]
fn a_workspace_that_did_not_end_says_why_and_one_whose_directory_stays_says_that() {
    let not_done = EndOutcome::Failed(Failure::NotDone {
        reason: "tmux does not answer".to_owned(),
    });
    let not_known = EndOutcome::Failed(Failure::NotKnown {
        reason: "no answer came".to_owned(),
    });
    let stays = EndOutcome::Ended {
        left: Some(LeftBehind {
            path: "/work/platform/0.19/links".into(),
            reason: "it holds `notes`".to_owned(),
        }),
        nothing_at: Vec::new(),
        files_at: Vec::new(),
    };
    for (outcome, tone, title, reason) in [
        (
            not_done,
            ToastTone::Failed,
            "platform/0.19/links was not archived",
            "tmux does not answer",
        ),
        (
            not_known,
            ToastTone::Failed,
            "It is not known whether platform/0.19/links was archived",
            "no answer came",
        ),
        (
            stays,
            ToastTone::Warning,
            "platform/0.19/links is archived, but not all of it went",
            "/work/platform/0.19/links stays: it holds `notes`.",
        ),
    ] {
        let mut inbox = holding_links_with_a_session();
        ask_to(&mut inbox, WorkspaceEnd::Archive);
        press(&mut inbox, "right");
        press(&mut inbox, "enter");

        let mut events = came_of_ending(&mut inbox, outcome);

        assert_eq!(events.remove(0), InboxEvent::QuestionClosed);
        let toast = said(events);
        assert_eq!((toast.tone, toast.title.as_str()), (tone, title));
        assert_eq!(toast.reason, reason);
    }
}

#[test]
fn that_nobody_knows_whether_a_workspace_ended_is_over_once_the_list_has_it_no_more() {
    let reason = || "no answer came".to_owned();
    for (failure, is_over) in [
        (Failure::NotKnown { reason: reason() }, true),
        (Failure::NotDone { reason: reason() }, false),
    ] {
        let mut inbox = holding_links_with_a_session();
        ask_to(&mut inbox, WorkspaceEnd::Archive);
        press(&mut inbox, "right");
        press(&mut inbox, "enter");
        let mut events = came_of_ending(&mut inbox, EndOutcome::Failed(failure));
        assert_eq!(events.remove(0), InboxEvent::QuestionClosed);
        let unsay = InboxEvent::Unsay(said(events).about);

        let without = group_changed(
            SECOND_REVISION,
            group("project:platform", "platform", vec![]),
        );
        let events = inbox.handle(InboxInput::Review(without), morning());
        assert!(!events.contains(&unsay), "it may only be on its way");
        assert!(inbox.wakes_at().is_some());
        let later = morning() + chrono::TimeDelta::seconds(1);
        let events = inbox.handle(InboxInput::TimePassed, later);
        assert_eq!(events.contains(&unsay), is_over);
        let events = inbox.handle(InboxInput::TimePassed, later);
        assert!(!events.contains(&unsay), "once");
    }
}

#[test]
fn the_question_whether_a_workspace_ends_closes_once_that_is_gone_but_not_while_it_ends() {
    for (is_answered, closes) in [(false, true), (true, false)] {
        let mut inbox = holding_links_with_a_session();
        ask_to(&mut inbox, WorkspaceEnd::Archive);
        if is_answered {
            press(&mut inbox, "right");
            press(&mut inbox, "enter");
        }

        let without = group_changed(
            SECOND_REVISION,
            group("project:platform", "platform", vec![]),
        );
        let events = inbox.handle(InboxInput::Review(without), morning());
        assert!(!events.contains(&InboxEvent::QuestionClosedByItself));
        assert!(inbox.question().is_some(), "it may only be on its way");
        let later = morning() + chrono::TimeDelta::seconds(1);
        let events = inbox.handle(InboxInput::TimePassed, later);
        let closed = events.contains(&InboxEvent::QuestionClosedByItself);
        assert_eq!(closed, closes);
        assert_eq!(inbox.question().is_none(), closes);
        assert_eq!(inbox.wakes_at(), None);
    }
}

#[test]
fn a_row_that_is_no_workspace_is_not_offered_to_end() {
    let is_offered = |inbox: &InboxState| {
        let offers = inbox.commands();
        offers
            .iter()
            .any(|it| matches!(it.command, InboxCommand::AskToEnd { .. }))
    };
    assert!(is_offered(&holding_links_with_a_session()));

    let mut not_adopted = links_that_can_take(&[]);
    not_adopted.adoption = Some(Adoption::NotAdopted);
    let mut inbox = holding_links(not_adopted);
    assert!(!is_offered(&inbox));
    assert_eq!(ask_to(&mut inbox, WorkspaceEnd::Remove), []);
}

#[test]
fn the_mail_of_a_workspace_goes_to_its_tile_and_says_so_when_there_is_none() {
    let mut inbox = InboxState::new();
    let now = fixtures::as_of();
    inbox.handle(InboxInput::Review(fixtures::snapshot_at(now)), now);
    let go = |workspace: &str| InboxInput::GoToWorkspace {
        workspace: workspace.parse().unwrap(),
    };

    let events = inbox.handle(go("platform/0.19/spike"), now);
    assert!(events.contains(&InboxEvent::WentToTheWorkspace));
    let selected = tiles(inbox.view()).find(|it| it.selected);
    assert_eq!(selected.expect("a tile").title, "spike");

    let events = inbox.handle(go("platform/gone"), now);
    assert!(
        matches!(events.as_slice(), [InboxEvent::Say(toast)] if toast.title.contains("platform/gone")),
        "{events:?}"
    );
}

#[test]
fn a_change_of_the_fixtures_has_no_dot_from_when_i_read_it_until_i_take_that_back() {
    let now = fixtures::as_of();
    let first = fixtures::snapshot_at(now);
    let mut stream = fixtures::InboxOfAStream::of(&first).expect("the first message");
    let mut inbox = InboxState::new();
    inbox.handle(InboxInput::Review(first), now);
    let dot = |inbox: &InboxState| {
        let tile = tiles(inbox.view()).find(|it| it.title == "operations");
        tile.expect("the first workspace").dot
    };
    assert_eq!(dot(&inbox), Some(Dot { new: Some(2) }));

    let changes = fixtures::changes().into_iter().map(|it| it.change);
    let mut mine = changes.filter(|it| it.branch == "feature/api/operations");
    let mine = mine.next().expect("its change");
    let said = stream.read(&mine, "1").expect("it was unread");
    inbox.handle(InboxInput::Review(said), now);

    assert_eq!(dot(&inbox), None);
    assert_eq!(stream.read(&mine, "1"), None, "it is read once");

    let (head, said) = stream.unread(&mine).expect("it was read");
    inbox.handle(InboxInput::Review(said), now);
    assert_eq!(head, "1");
    assert_eq!(dot(&inbox), Some(Dot { new: Some(2) }));
}

#[test]
fn what_i_want_of_github_is_told_to_be_not_asked_when_it_is_off_waits_or_is_no_source() {
    let later = morning() + chrono::TimeDelta::minutes(1);
    let told = |sources: Vec<Source>| {
        let mut inbox = holding(Vec::new());
        inbox.handle(sources_changed(SECOND_REVISION, sources), morning());
        let events = inbox.handle(InboxInput::GitHubWanted, morning());
        let mut said = events.into_iter().map(|event| match event {
            InboxEvent::Say(toast) => (toast.title, toast.reason),
            other => panic!("{other:?}"),
        });
        said.next()
    };
    let github = |error| {
        let status = SourceStatus::Old {
            since: morning(),
            error,
        };
        vec![source("github.com", status)]
    };
    let title = |says: &str| Some(says.to_owned());
    let titled = |sources| told(sources).map(|(title, _)| title);
    assert_eq!(titled(github(ForgeError::NotSignedIn)), None);
    assert_eq!(
        titled(github(ForgeError::SwitchedOff)),
        title("GitHub is switched off")
    );
    let waits = ForgeError::AskedToWait { until: later };
    let (waits, then) = told(github(waits)).expect("I am told");
    assert_eq!(waits, "GitHub asks to wait");
    assert_eq!(then, "A refresh after that asks it again.");
    assert_eq!(titled(Vec::new()), title("GitHub is not asked"));
}

#[test]
fn a_change_that_two_workspaces_have_is_the_one_of_mine() {
    let has_it = |id: &str| Row {
        attachments: vec![branch("fix/retry", Some("main"))],
        ..row(id)
    };
    let rows = vec![has_it("one"), has_it("two"), row("three")];
    let mut inbox = holding(vec![group(WIDGETS_GROUP, "widgets", rows)]);
    let goes = || InboxCommand::GoToChange {
        change: change_ref("fix/retry"),
    };
    for (from, to) in [("two", "two"), ("three", "one")] {
        command(&mut inbox, select(from));
        command(&mut inbox, goes());
        assert_eq!(selected(inbox.view()), Some(to), "from {from}");
    }
}

#[test]
fn a_change_that_my_workspace_has_at_another_repository_is_the_one_of_mine() {
    let gizmos = repository_of_links("gizmos", Some(20), READ);
    let widgets = repository_of_links("widgets", Some(21), READ);
    let change = ChangeRef {
        repository: "example.com/acme/widgets".parse().expect("a repository"),
        branch: "fix/links".to_owned(),
    };
    let elsewhere = Row {
        attachments: widgets.attachments.clone(),
        ..row("elsewhere")
    };
    let rows = vec![elsewhere, links(vec![gizmos, widgets])];
    let mut inbox = holding(vec![group("project:platform", "platform", rows)]);

    command(&mut inbox, select(GIZMOS_OF_LINKS));
    let events = command(&mut inbox, InboxCommand::GoToChange { change });
    assert_eq!(came_to(&events), Some((WIDGETS_OF_LINKS, SelectedBy::Me)));
}

#[test]
fn a_change_of_a_workspace_under_mine_comes_before_the_one_of_another() {
    let has_it = |id: &str| Row {
        attachments: vec![branch("fix/retry", Some("main"))],
        ..row(id)
    };
    let gizmos = repository_of_links("gizmos", Some(20), READ);
    let rows = vec![has_it("elsewhere"), links(vec![gizmos, has_it("under")])];
    let mut inbox = holding(vec![group("project:platform", "platform", rows)]);

    command(&mut inbox, select(GIZMOS_OF_LINKS));
    let change = change_ref("fix/retry");
    let events = command(&mut inbox, InboxCommand::GoToChange { change });
    assert_eq!(came_to(&events), Some(("under", SelectedBy::Me)));
}

#[test]
fn a_change_without_a_row_says_so_and_leaves_the_selection() {
    let mut inbox = holding(Vec::new());
    let change = ChangeRef {
        repository: "github.com/acme/gadgets".parse().expect("a repository"),
        branch: "gone".into(),
    };
    let goes = InboxCommand::GoToChange {
        change: change.clone(),
    };
    let events = command(&mut inbox, goes);
    let [InboxEvent::Say(toast), InboxEvent::ChangeNotListed(gone)] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert_eq!(gone, &change);
    assert_eq!(toast.title, "`gone` is not in the list");
}

#[test]
fn a_card_says_how_many_stamps_were_answered_in_all_its_repositories() {
    let answered = |repository, answered| Row {
        answered,
        ..repository_of_links(repository, None, READ)
    };
    let inbox = |children| {
        let inbox = holding_links(links(children));
        let links = tiles(inbox.view()).find(|tile| tile.title == "links");
        let links = links.expect("the workspace");
        (links.answered, links.dot)
    };
    let (of_none, dot) = inbox(vec![answered("gizmos", 0), answered("widgets", 0)]);
    assert_eq!(of_none, 0);
    let of_both = inbox(vec![answered("gizmos", 2), answered("widgets", 1)]);
    assert_eq!(of_both, (3, dot), "they make nothing unread");
}

/// The workspace `links` and the row `scratch`, as a daemon says them that started again and cannot read one place.
fn links_beside_scratch(looked: Looked) -> InboxState {
    let rows = vec![links_that_can_take(&["docs"]), row(SCRATCH)];
    let groups = vec![group("project:platform", "platform", rows)];
    let mut inbox = holding(groups.clone());
    inbox.handle(
        said_by(another_run(), FIRST_REVISION, looked, groups),
        morning(),
    );
    command(&mut inbox, select("links"));
    inbox
}

fn links_leaves(inbox: &mut InboxState) {
    let rest = group("project:platform", "platform", vec![row(SCRATCH)]);
    inbox.handle(
        InboxInput::Review(group_changed(SECOND_REVISION, rest)),
        morning(),
    );
}

#[test]
fn a_workspace_that_ended_leaves_the_main_area_though_a_search_never_ends() {
    for looked in [Looked::NotEverywhere, Looked::WhereItCould] {
        let mut answer_first = links_beside_scratch(looked);
        came_of_ending(&mut answer_first, ended());
        let until_it_leaves = main_area(&answer_first).map(|(row, _)| row.to_owned());
        links_leaves(&mut answer_first);

        let mut row_first = links_beside_scratch(looked);
        links_leaves(&mut row_first);
        let until_the_answer = main_area(&row_first).map(|(row, _)| row.to_owned());
        came_of_ending(&mut row_first, ended());

        assert_eq!(until_it_leaves.as_deref(), Some("links"));
        assert_eq!(until_the_answer.as_deref(), Some("links"));
        for inbox in [answer_first, row_first] {
            assert_eq!(selected(inbox.view()), Some(SCRATCH));
            assert_eq!(main_area(&inbox), Some((SCRATCH, vec![])));
        }
    }
}

#[test]
fn no_command_acts_on_the_selected_workspace_while_the_main_area_is_about_another() {
    let end = WorkspaceEnd::Remove;
    let other = || Row {
        full_title: Some("platform/other".to_owned()),
        can_join: vec!["example.com/acme/docs".parse().unwrap()],
        ..row("other")
    };
    let mut inbox = links_beside_scratch(Looked::WhereItCould);
    let rest = group("project:platform", "platform", vec![other()]);
    inbox.handle(
        InboxInput::Review(group_changed(SECOND_REVISION, rest)),
        morning(),
    );

    assert_eq!(selected(inbox.view()), Some("other"));
    assert_eq!(main_area(&inbox).map(|(row, _)| row), Some("links"));
    assert_eq!(ask_to(&mut inbox, end), []);
    assert_eq!(additions(&inbox).len(), 0);

    command(&mut inbox, select("other"));
    assert_eq!(additions(&inbox).len(), 1);
    assert_eq!(ask_to(&mut inbox, end), opened());
}

#[test]
fn a_session_that_another_row_names_goes_there_after_a_moment_though_a_search_never_ends() {
    let on_scratch = |inbox: &mut InboxState, now| {
        let named = Row {
            attachments: a_session_of_login()[0].rows[0].attachments.clone(),
            ..row(SCRATCH)
        };
        let rows = group(WIDGETS_GROUP, "acme/widgets", vec![named]);
        let said = InboxInput::Review(group_changed(SECOND_REVISION, rows));
        inbox.handle(said, now);
        let select = InboxInput::Command(select(SCRATCH));
        inbox.handle(select, now);
    };
    let there = Some((SCRATCH, vec!["claude"]));

    let mut at_once = holding(a_session_of_login());
    let looked = Looked::WhereItCould;
    let again = said_by(another_run(), FIRST_REVISION, looked, a_session_of_login());
    at_once.handle(again, morning());
    on_scratch(&mut at_once, morning());
    let before = main_area(&at_once).map(|(_, sessions)| sessions.len());
    let goes_at = at_once.wakes_at().expect("it goes there some time");
    at_once.handle(InboxInput::TimePassed, goes_at);
    // Nothing named it for an hour, so its own row is not on its way.
    let mut long_missing = while_it_is_searched();
    on_scratch(&mut long_missing, morning() + chrono::TimeDelta::hours(1));

    assert_eq!(before, Some(0));
    assert_eq!(main_area(&at_once), there);
    assert_eq!(at_once.wakes_at(), None);
    assert_eq!(main_area(&long_missing), there);
}

/// The workspaces `links` of `platform` and `kept` of `away`, and `scratch`, in an inbox that was at `selects` when the
/// daemon started again. That one has them all, and one place that it cannot read.
fn with_a_place_that_cannot_be_read(selects: &str) -> InboxState {
    let groups = vec![
        group("project:platform", "platform", vec![links(vec![])]),
        group("project:away", "away", vec![row("kept")]),
        group(WIDGETS_GROUP, "acme/widgets", vec![row(SCRATCH)]),
    ];
    let mut inbox = holding(groups.clone());
    let looked = Looked::WhereItCould;
    let said = said_by(another_run(), FIRST_REVISION, looked, groups);
    inbox.handle(said, morning());
    command(&mut inbox, select(selects));
    inbox
}

#[test]
fn what_goes_after_the_first_search_is_gone_after_a_moment_though_a_place_cannot_be_read() {
    let later = morning() + chrono::TimeDelta::hours(1);
    for (project, workspace) in [("platform", "links"), ("away", "kept")] {
        let mut inbox = with_a_place_that_cannot_be_read(workspace);
        let project_group = format!("project:{project}");

        // It ended on the command line.
        let removed = group_removed(SECOND_REVISION, &project_group);
        inbox.handle(InboxInput::Review(removed), later);
        let for_a_moment = main_area(&inbox).map(|(row, _)| row.to_owned());
        let gone_at = inbox.wakes_at().expect("it is gone some time");
        inbox.handle(InboxInput::TimePassed, gone_at);
        let after = main_area(&inbox).map(|(row, _)| row.to_owned());
        let selected_then = selected(inbox.view()).map(str::to_owned);

        // Long after that somebody makes one with the same name.
        let again = group(&project_group, project, vec![row(workspace)]);
        let again = InboxInput::Review(group_changed(THIRD_REVISION, again));
        inbox.handle(again, later + chrono::TimeDelta::hours(1));

        assert_eq!(for_a_moment.as_deref(), Some(workspace));
        assert!(
            gone_at <= later + chrono::TimeDelta::seconds(1),
            "{gone_at}"
        );
        assert_ne!(after.as_deref(), Some(workspace));
        assert_eq!(after, selected_then);
        assert_eq!(selected(inbox.view()), selected_then.as_deref());
    }
}

#[test]
fn what_was_missing_before_the_first_search_was_over_stays_while_a_place_cannot_be_read() {
    let shown = Some((LOGIN, vec!["claude"]));
    let mut inbox = while_it_is_searched();
    let over_at = morning() + chrono::TimeDelta::minutes(5);
    let over = sources_changed(SECOND_REVISION, vec![rows_looked_for(Looked::WhereItCould)]);
    inbox.handle(over, over_at);
    assert_eq!(inbox.wakes_at(), None, "it waits for the place");

    // A project that I declare is a new place to search, and changes nothing for what is missing.
    let declared = vec![rows_looked_for(Looked::NotEverywhere)];
    let declared = sources_changed(THIRD_REVISION, declared);
    let much_later = over_at + chrono::TimeDelta::hours(1);
    inbox.handle(declared, much_later);
    let events = inbox.handle(InboxInput::TimePassed, much_later);
    assert_eq!(changes_gone(events), []);
    assert_eq!(main_area(&inbox), shown);

    let read = vec![rows_looked_for(Looked::Everywhere)];
    inbox.handle(sources_changed(THIRD_REVISION + 1, read), much_later);
    assert_eq!(main_area(&inbox), shown);
    let gone_at = inbox.wakes_at().expect("they are gone some time");
    let events = inbox.handle(InboxInput::TimePassed, gone_at);
    assert_eq!(changes_gone(events), [change_ref("feat/login")]);
    assert_eq!(main_area(&inbox), Some((SCRATCH, vec![])));
}

#[test]
fn a_workspace_that_i_make_again_with_the_name_of_one_that_ended_stays_for_a_moment_when_it_leaves()
{
    let mut inbox = links_beside_scratch(Looked::Everywhere);
    came_of_ending(&mut inbox, ended());
    // The row of the first one never went, as far as this HQ heard.
    inbox.handle(made("platform/0.19/links"), morning());

    links_leaves(&mut inbox);

    assert_eq!(main_area(&inbox).map(|(row, _)| row), Some("links"));
}

#[test]
fn whoever_sent_a_message_is_found_by_its_name_and_otherwise_i_am_at_its_workspace() {
    let mut inbox = InboxState::new();
    let now = fixtures::as_of();
    inbox.handle(InboxInput::Review(fixtures::snapshot_at(now)), now);
    inbox.handle(InboxInput::Sessions(fixtures::sessions_at(now)), now);
    let workspace = "platform/0.19/fail-fetch";
    let go = |session: &str| InboxInput::GoToSessionOfThen {
        workspace: workspace.parse().unwrap(),
        session: SessionOfThen::Called(session.parse().unwrap()),
    };
    let to_the_workspace = InboxInput::GoToWorkspace {
        workspace: workspace.parse().unwrap(),
    };
    inbox.handle(to_the_workspace, now);
    let there = inbox.view().main.clone().expect("it is open").sessions;
    let first = there.first().expect("a session");

    let events = inbox.handle(go(&first.name), now);
    assert!(events.contains(&InboxEvent::SessionChosen(first.id.clone())));
    let events = inbox.handle(go("nobody"), now);
    assert!(events.contains(&InboxEvent::WentToTheWorkspace));
}
