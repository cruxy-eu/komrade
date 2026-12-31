//! Which files Changes lists since my last look, where it opens, and what I mark on them.

use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_change::overview::OverviewCommand;
use komrade_hq_change::{
    AllFilesRow, ChangeCommand, ChangeEvent, ChangeInput, ChangeMark, ChangeMessage, ChangeOptions,
    ChangeState, ChangeView, Code, DiffScope, FilesView, ListAt, ListCommand, MarkWas, Marks,
    MarksNote, MarksView, NoFiles, NotMarked, OpensOn, Operation, Shows, Subject, TreeRow, Write,
    Wrote, fixtures,
};
use komrade_hq_shell::{ChangeRef, FilePath, Focus, Goes, RowId, SelectedBy, Sends, StepId};
use komrade_review_api::{
    AddComment, ChangeContent, ChangeFiles, ChangedFile, ContentChange, FileMarks, FileSince,
    FileStatus, FilesAtHead, FilesMarked, HeadsNow, LineRange, MarkError, MarkMoves, MarkRead,
    MarkSeen, MarkSeenError, MarkViewed, MarkViewedError, OnThePlace, Place, ReadState, Says,
    SinceSeen, Sits, Span, StampKind, Stands, ThreadNow, Threads, Timestamp, UnmarkViewed,
    ViewState,
};

const BASE: &str = "0000000000000000000000000000000000000000";
const HEAD: &str = "1111111111111111111111111111111111111111";
const NEXT_HEAD: &str = "2222222222222222222222222222222222222222";

/// Each file of the change: its first line is another one, and a line comes after it.
const FILES: [&str; 4] = ["a.rs", "b.rs", "c.rs", "d.rs"];

fn change() -> ChangeRef {
    ChangeRef {
        repository: "example.com/acme/widgets".parse().expect("a repository"),
        branch: "feature/new".to_owned(),
    }
}

fn patch(path: &str) -> String {
    format!(
        "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,2 +1,3 @@\n-old\n+new\n+more\n same\n"
    )
}

fn files_at(head: &str, paths: &[&str], since: SinceSeen) -> ChangeFiles {
    let files = paths.iter().map(|path| ChangedFile {
        path: (*path).to_owned(),
        old_path: None,
        status: FileStatus::Modified,
        binary: false,
        added: 2,
        removed: 1,
        patch: patch(path),
    });
    ChangeFiles::Ready(FilesAtHead {
        head: head.to_owned(),
        base: BASE.to_owned(),
        fetched_at: None,
        commits: Vec::new(),
        files: files.collect(),
        marks: FileMarks {
            since,
            viewed: Vec::new(),
        },
    })
}

fn run_of(start: u32, count: u32) -> LineRange {
    LineRange { start, count }
}

/// Of `paths`, the ones of `new` are new: the old first line that is gone, and the line that was added after it.
fn compared(paths: &[&str], new: &[&str]) -> SinceSeen {
    let files = paths.iter().map(|path| match new.contains(path) {
        true => FileSince::New {
            added: vec![run_of(2, 1)],
            removed: vec![run_of(1, 1)],
        },
        false => FileSince::Same,
    });
    SinceSeen::Compared {
        files: files.collect(),
        left: Vec::new(),
    }
}

/// A window that I opened the change in, and the revision its stream is at.
struct Window {
    state: ChangeState,
    revision: u64,
}

impl Window {
    /// It shows the change, whose files are there and stand as `since`.
    fn opened_at(since: SinceSeen) -> Self {
        let mut window = Self {
            state: ChangeState::new(),
            revision: 1,
        };
        window.show("worktree:/work/widgets");
        window.hears(StreamMessage::Snapshot(Snapshot {
            run: RunId::from_random_bits(7),
            revision: Revision::new(1),
            state: ChangeContent {
                files: files_at(HEAD, &FILES, since),
                ..ChangeContent::default()
            },
        }));
        window
    }

    fn show(&mut self, row: &str) {
        self.state.handle(ChangeInput::Show {
            subject: Subject::one(RowId::new(row), change()),
            by: SelectedBy::Me,
        });
    }

    fn hears(&mut self, message: ChangeMessage) {
        self.hears_on(&change(), message);
    }

    fn hears_on(&mut self, change: &ChangeRef, message: ChangeMessage) {
        self.state.handle(ChangeInput::Content {
            change: change.clone(),
            message: Box::new(message),
        });
    }

    fn hears_of(&mut self, what: ContentChange) {
        self.hears_what_changed(&change(), what);
    }

    fn hears_what_changed(&mut self, on: &ChangeRef, change: ContentChange) {
        self.revision += 1;
        let revision = Revision::new(self.revision);
        self.hears_on(on, StreamMessage::Change(Change { revision, change }));
    }

    /// Review worked out that `new` are new at `head`, and that I viewed `viewed`.
    fn is_marked(&mut self, head: &str, since: SinceSeen, viewed: &[&str]) {
        self.hears_of(ContentChange::FilesMarked(marked(head, since, viewed)));
    }

    /// The stream says that the change is `state` for the head that counts.
    fn counts_as(&mut self, state: ReadState) {
        self.hears_of(ContentChange::HeadsChanged(HeadsNow {
            state: Some(state),
            ..HeadsNow::default()
        }));
    }

    /// Of the files of `change` the ones of `new` are new now.
    fn has_new(&mut self, change: &ChangeRef, new: &[&str]) {
        let marked = marked(HEAD, compared(&FILES, new), &[]);
        self.hears_what_changed(change, ContentChange::FilesMarked(marked));
    }

    /// The stream says that `threads` are on the change.
    fn has_threads(&mut self, threads: Vec<ThreadNow>) {
        let threads = Threads::Ready { threads };
        self.hears_of(ContentChange::ThreadsChanged { threads });
    }

    /// Review did what it was asked for last.
    fn is_done(&mut self) -> Vec<ChangeEvent> {
        self.state.handle(ChangeInput::Marked(Ok(MarkWas::Viewed(
            ViewState::NotViewed,
        ))))
    }

    fn does(&mut self, command: ChangeCommand) -> Vec<ChangeEvent> {
        self.state.handle(ChangeInput::Command(command))
    }

    /// What `key` does in Changes.
    fn presses(&mut self, key: &str) -> Vec<ChangeEvent> {
        let command = self.state.command_for(key, Focus::Commands);
        self.does(command.expect("the key does something"))
    }

    fn files(&self) -> &FilesView {
        match self.state.view() {
            ChangeView::Files(files) => files,
            other => panic!("no files: {other:?}"),
        }
    }

    /// The listed files that are no new ones, and are there for what I did not send.
    fn kept(&self) -> Vec<&str> {
        let rows = self.files().tree.rows.iter();
        let kept = rows.filter_map(|row| match row {
            TreeRow::File(file) if file.stands.is_kept => Some(file.path.as_str()),
            _ => None,
        });
        kept.collect()
    }

    fn listed(&self) -> Vec<&str> {
        let rows = self.files().tree.rows.iter();
        let files = rows.filter_map(|row| match row {
            TreeRow::File(file) => Some(file.path.as_str()),
            TreeRow::Folder(_) | TreeRow::Unchanged(_) => None,
        });
        files.collect()
    }

    fn at(&self) -> &str {
        match &self.files().tree.rows[self.files().at.expect("I am at a file")] {
            TreeRow::File(file) => file.path.as_str(),
            other => panic!("no file: {other:?}"),
        }
    }

    fn marks(&self) -> &MarksView {
        self.state
            .side()
            .marks
            .as_ref()
            .expect("files that changed")
    }

    /// The lines with a yellow edge in the file I am at: the text of each.
    fn new_lines(&self) -> Vec<&str> {
        let Code::File(diff) = &self.files().code else {
            panic!("one file is shown");
        };
        let rows = diff.hunks.iter().flat_map(|hunk| &hunk.rows);
        let cells = rows.flat_map(|row| [&row.old, &row.new]).flatten();
        let new = cells.filter(|cell| cell.unseen);
        new.map(|cell| &*cell.text).collect()
    }
}

fn marked(head: &str, since: SinceSeen, viewed: &[&str]) -> FilesMarked {
    FilesMarked {
        head: head.to_owned(),
        base: BASE.to_owned(),
        fetched_at: None,
        marks: FileMarks {
            since,
            viewed: viewed.iter().map(|path| (*path).to_owned()).collect(),
        },
    }
}

/// What review was asked to mark in `events`.
fn asked(events: &[ChangeEvent]) -> Vec<&ChangeMark> {
    let marks = events.iter().filter_map(|event| match event {
        ChangeEvent::MarkAsked(mark) => Some(mark),
        _ => None,
    });
    marks.collect()
}

/// A stamp on the second line of `path`, with the number and the ID `number`.
fn stamp(number: u32, path: &str, stands: Stands) -> ThreadNow {
    let place = Place {
        old: None,
        new: Some(Span {
            start: 2,
            count: 1,
            columns: None,
        }),
    };
    let add = Write::Add(AddComment {
        repository: change().repository,
        branch: change().branch,
        head: HEAD.to_owned(),
        path: path.to_owned(),
        place: place.clone(),
        says: Says {
            stamp: Some(StampKind::Why),
            words: None,
            suggestion: None,
        },
        saw: OnThePlace::Nothing,
    });
    let wrote = fixtures::Desk::default().write(add, Timestamp::UNIX_EPOCH);
    let Ok(Wrote::Changed(changed)) = wrote else {
        panic!("a stamp is there now");
    };
    let mut thread = changed.thread;
    thread.id = number;
    thread.comment.number = number;
    thread.stands = stands;
    let path = path.to_owned();
    ThreadNow {
        thread,
        sits: Sits::At { path, place },
    }
}

fn go_to(path: &str) -> ChangeCommand {
    ChangeCommand::SelectFile {
        path: FilePath::new(path),
    }
}

#[test]
fn a_change_opens_on_its_first_file_and_goes_to_the_first_new_one_once_that_is_known() {
    let mut window = Window::opened_at(SinceSeen::Comparing);
    assert_eq!((window.at(), window.listed()), ("a.rs", FILES.to_vec()));
    assert_eq!(window.marks().new, None, "nothing is told apart yet");

    window.is_marked(HEAD, compared(&FILES, &["b.rs", "d.rs"]), &[]);

    assert_eq!(
        (window.at(), window.listed()),
        ("b.rs", vec!["b.rs", "d.rs"])
    );
    assert_eq!(
        (window.marks().new, window.marks().shows),
        (Some(2), Shows::New)
    );
    assert_eq!(window.marks().files, 4, "the change still has all of them");
}

#[test]
fn the_window_says_that_i_scrolled_for_as_long_as_i_did_nothing() {
    for since in [SinceSeen::Comparing, compared(&FILES, &["b.rs"])] {
        let mut window = Window::opened_at(since);
        assert!(window.files().i_did_nothing);
        window.does(ChangeCommand::Scrolled);
        assert!(!window.files().i_did_nothing);
    }
}

#[test]
fn whoever_did_something_before_it_was_known_stays_where_they_are() {
    let did = [
        (ChangeCommand::Scrolled, "a.rs"),
        (go_to("c.rs"), "c.rs"),
        (ChangeCommand::ToggleLayout, "a.rs"),
    ];
    for (command, at) in did {
        let mut window = Window::opened_at(SinceSeen::Comparing);
        window.does(command.clone());
        window.is_marked(HEAD, compared(&FILES, &["b.rs"]), &[]);

        assert_eq!(
            (window.at(), window.marks().shows),
            (at, Shows::All),
            "{command:?}"
        );
        assert_eq!(window.listed(), FILES);
        assert_eq!(
            window.marks().new,
            Some(1),
            "and the new ones are one click away"
        );
    }
}

#[test]
fn what_i_do_in_the_overview_is_nothing_among_the_files() {
    let did = [
        vec![ChangeCommand::InTheOverview(OverviewCommand::Next)],
        vec![ChangeCommand::LeaveTheOverview],
        vec![ChangeCommand::ToggleOverview, ChangeCommand::ToggleOverview],
        vec![ChangeCommand::GoToTheStack],
    ];
    for commands in did {
        let mut window = Window::opened_at(SinceSeen::Comparing);
        window.does(ChangeCommand::ToggleOverview);
        for command in &commands {
            window.does(command.clone());
        }
        window.is_marked(HEAD, compared(&FILES, &["b.rs"]), &[]);
        assert_eq!(
            (window.at(), window.listed()),
            ("b.rs", vec!["b.rs"]),
            "{commands:?}"
        );
    }
}

#[test]
fn whoever_reads_a_new_file_already_stays_at_it_with_every_file_listed_too() {
    let mut window = Window::opened_at(SinceSeen::Comparing);
    window.does(go_to("d.rs"));
    window.is_marked(HEAD, compared(&FILES, &["b.rs", "d.rs"]), &[]);
    assert_eq!((window.at(), window.listed()), ("d.rs", FILES.to_vec()));
}

#[test]
fn a_change_whose_new_files_are_known_opens_on_them_at_once() {
    let mut window = Window::opened_at(compared(&FILES, &["c.rs"]));
    assert_eq!((window.at(), window.listed()), ("c.rs", vec!["c.rs"]));

    window.does(ChangeCommand::Show { shows: Shows::All });
    assert_eq!((window.at(), window.listed()), ("c.rs", FILES.to_vec()));
    window.show("worktree:/work/other");
    assert_eq!(
        window.listed(),
        ["c.rs"],
        "another row begins with the new ones again"
    );
}

#[test]
fn a_line_that_is_gone_is_marked_as_new_too_and_the_file_says_which_of_the_new_ones_it_is() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs", "d.rs"]));
    window.does(go_to("d.rs"));

    assert_eq!(window.new_lines(), ["old", "more"]);
    let head = window.files().code.head().expect("a file");
    let nth = head.nth.expect("it is new");
    assert_eq!((nth.nth, nth.of), (2, 2));

    window.does(ChangeCommand::ToggleNew);
    window.does(go_to("a.rs"));
    assert_eq!(window.new_lines(), [] as [&str; 0]);
    assert_eq!(window.files().code.head().expect("a file").nth, None);
}

#[test]
fn a_file_that_is_not_among_the_new_ones_can_be_gone_to_all_the_same() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs"]));
    window.does(go_to("d.rs"));
    assert_eq!((window.at(), window.marks().shows), ("d.rs", Shows::All));
}

#[test]
fn without_a_seen_mark_every_file_is_there_with_no_edge_and_nothing_to_switch() {
    for (since, note) in [
        (SinceSeen::NeverSeen, None),
        (SinceSeen::Lost, Some(MarksNote::Lost)),
        (compared(&FILES, &[]), Some(MarksNote::NothingNew)),
    ] {
        let window = Window::opened_at(since.clone());
        assert_eq!(window.listed(), FILES, "{since:?}");
        assert_eq!((window.marks().new, window.marks().note), (None, note));
        assert_eq!(window.new_lines(), [] as [&str; 0]);
    }
}

#[test]
fn a_push_leaves_me_at_the_file_i_read() {
    let opened = ["b.rs", "d.rs"];
    // I did nothing yet, scrolled, or went to a file: the list narrows again by itself in the first case alone.
    let scrolled = || Some(ChangeCommand::Scrolled);
    let went = || Some(go_to("d.rs"));
    for (did, at, new, shows) in [
        (None, "b.rs", vec!["a.rs", "b.rs", "d.rs"], Shows::New),
        (None, "b.rs", vec!["a.rs", "d.rs"], Shows::All),
        (scrolled(), "b.rs", vec!["a.rs", "b.rs", "d.rs"], Shows::All),
        (went(), "d.rs", vec!["a.rs", "b.rs", "d.rs"], Shows::All),
        (went(), "d.rs", vec!["a.rs", "b.rs"], Shows::All),
    ] {
        let mut window = Window::opened_at(compared(&FILES, &opened));
        if let Some(command) = did.clone() {
            window.does(command);
        }
        assert_eq!((window.at(), window.marks().shows), (at, Shows::New));

        let pushed = files_at(NEXT_HEAD, &FILES, SinceSeen::Comparing);
        window.hears_of(ContentChange::FilesChanged(pushed));
        assert_eq!((window.at(), window.marks().shows), (at, Shows::All));

        window.is_marked(NEXT_HEAD, compared(&FILES, &new), &[]);
        assert_eq!(
            (window.at(), window.marks().shows),
            (at, shows),
            "after {did:?}, with {new:?} new"
        );
        let listed = match shows {
            Shows::New => new,
            Shows::All => FILES.to_vec(),
        };
        assert_eq!(window.listed(), listed);
    }
}

#[test]
fn marks_of_another_head_than_the_shown_one_change_nothing() {
    let mut window = Window::opened_at(SinceSeen::Comparing);
    window.is_marked(NEXT_HEAD, compared(&FILES, &["b.rs"]), &["a.rs"]);
    assert_eq!(
        (window.listed(), window.marks().viewed),
        (FILES.to_vec(), 0)
    );
}

#[test]
fn marks_that_were_set_while_the_stream_was_down_are_shown_when_it_is_back() {
    let mut window = Window::opened_at(SinceSeen::Comparing);
    let mut files = files_at(HEAD, &FILES, compared(&FILES, &["b.rs"]));
    if let ChangeFiles::Ready(at) = &mut files {
        at.marks.viewed.push("c.rs".to_owned());
    }
    window.hears(StreamMessage::Resync(Snapshot {
        run: RunId::from_random_bits(7),
        revision: Revision::new(9),
        state: ChangeContent {
            files,
            ..ChangeContent::default()
        },
    }));
    assert_eq!((window.at(), window.listed()), ("b.rs", vec!["b.rs"]));
    assert_eq!(window.marks().viewed, 1);
}

const WORKSPACE: &str = "workspace:acme/new";

/// The changes of the two repositories of a workspace.
fn gadgets_and_widgets() -> [ChangeRef; 2] {
    ["gadgets", "widgets"].map(|name| ChangeRef {
        repository: format!("example.com/acme/{name}").parse().expect("one"),
        branch: "feature/new".to_owned(),
    })
}

/// The row of the workspace while it has `changes`, at the first one of them.
fn workspace_of(changes: &[ChangeRef]) -> ChangeInput {
    ChangeInput::Show {
        subject: Subject::Changes {
            row: RowId::new(WORKSPACE),
            changes: changes.to_vec(),
            at: Some(changes[0].clone()),
        },
        by: SelectedBy::Me,
    }
}

fn snapshot(since: SinceSeen) -> ChangeMessage {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(7),
        revision: Revision::new(1),
        state: ChangeContent {
            files: files_at(HEAD, &FILES, since),
            ..ChangeContent::default()
        },
    })
}

/// A window at the first of two repositories, whose files stand as `since` says of each.
fn two_repositories(scope: DiffScope, since: [SinceSeen; 2]) -> (Window, [ChangeRef; 2]) {
    let changes = gadgets_and_widgets();
    let options = ChangeOptions {
        scope,
        ..ChangeOptions::default()
    };
    let mut window = Window {
        state: ChangeState::with_options(options),
        revision: 1,
    };
    window.state.handle(workspace_of(&changes));
    for (change, since) in changes.iter().zip(since) {
        window.hears_on(change, snapshot(since));
    }
    (window, changes)
}

#[test]
fn a_repository_with_nothing_new_keeps_me_and_the_switch_goes_to_the_one_that_has_it() {
    let since = [compared(&FILES, &[]), compared(&FILES, &["b.rs"])];
    let (mut window, [gadgets, widgets]) = two_repositories(DiffScope::OneFile, since);
    assert_eq!(window.files().change.as_ref(), Some(&gadgets));
    assert_eq!(window.at(), "gadgets/a.rs");
    let marks = window.marks();
    assert_eq!(
        (marks.files, marks.new, marks.shows),
        (8, Some(1), Shows::All)
    );

    window.does(ChangeCommand::ToggleNew);
    assert_eq!(
        (window.at(), window.listed()),
        ("widgets/b.rs", vec!["widgets/b.rs"])
    );
    assert_eq!(window.files().change.as_ref(), Some(&widgets));

    let events = window.presses("r");
    let [ChangeMark::Seen(seen)] = asked(&events)[..] else {
        panic!("it is about the repository I am at");
    };
    assert_eq!(seen.repository, widgets.repository);
}

#[test]
fn a_workspace_opens_on_what_is_new_in_my_repository_whichever_is_said_first() {
    let changes = gadgets_and_widgets();
    for order in [[0, 1], [1, 0]] {
        let mut window = Window {
            state: ChangeState::new(),
            revision: 1,
        };
        window.state.handle(workspace_of(&changes));
        for at in order {
            window.hears_on(&changes[at], snapshot(compared(&FILES, &["c.rs"])));
        }
        assert_eq!(
            (window.at(), window.listed()),
            ("gadgets/c.rs", vec!["gadgets/c.rs", "widgets/c.rs"]),
            "{order:?}"
        );
    }
}

/// The mark of `R` comes on the stream, and so does one that is set from somewhere else.
#[test]
fn a_file_that_i_read_stays_there_when_it_is_not_new_any_more_and_every_file_is_listed() {
    for scope in [DiffScope::OneFile, DiffScope::AllFiles] {
        let since = [
            compared(&FILES, &["b.rs", "c.rs"]),
            compared(&FILES, &["d.rs"]),
        ];
        let (mut window, [gadgets, _]) = two_repositories(scope, since);
        window.does(go_to("gadgets/c.rs"));
        assert_eq!(window.marks().shows, Shows::New);

        window.presses("r");
        window.is_done();
        window.has_new(&gadgets, &[]);

        assert_eq!(window.at(), "gadgets/c.rs", "{scope:?}");
        assert_eq!(
            (window.marks().shows, window.marks().new),
            (Shows::All, Some(1))
        );
        assert_eq!(window.listed().len(), 8);
        assert!(!matches!(window.files().code, Code::NoFile));
        assert!(
            window
                .files()
                .parts
                .iter()
                .all(|part| part.no_files.is_none())
        );
    }
}

#[test]
fn a_repository_of_which_nothing_is_new_says_so_and_not_that_it_has_no_file() {
    for scope in [DiffScope::OneFile, DiffScope::AllFiles] {
        let since = [compared(&FILES, &["b.rs"]), compared(&FILES, &["d.rs"])];
        let (mut window, [gadgets, widgets]) = two_repositories(scope, since);
        window.has_new(&widgets, &[]);

        assert_eq!(
            (window.at(), window.listed()),
            ("gadgets/b.rs", vec!["gadgets/b.rs"])
        );
        let parts = window.files().parts.iter();
        let no_files: Vec<_> = parts.map(|part| part.no_files).collect();
        assert_eq!(no_files, [None, Some(NoFiles::NothingNew)], "{scope:?}");

        window.state.handle(ChangeInput::Show {
            subject: Subject::Changes {
                row: RowId::new(WORKSPACE),
                changes: vec![gadgets, widgets.clone()],
                at: Some(widgets),
            },
            by: SelectedBy::Me,
        });
        let files = window.files();
        assert_eq!(files.at, None);
        match &files.code {
            Code::NoFile => assert_eq!(scope, DiffScope::OneFile),
            Code::AllFiles(all) => {
                let mut rows = (0..all.rows()).filter_map(|row| all.row(row));
                assert!(rows.any(|row| row == AllFilesRow::NoFiles { change: 1 }));
            }
            Code::File(_) => panic!("it has no file to show"),
        }
    }
}

#[test]
fn a_repository_that_joins_or_leaves_narrows_the_list_only_while_i_did_nothing() {
    let [gadgets, widgets] = gadgets_and_widgets();
    let both = [gadgets.clone(), widgets.clone()];
    let alone = [gadgets.clone()];
    let nothing_new = || compared(&FILES, &[]);
    let one_new = || compared(&FILES, &["b.rs"]);

    // One joins with new files, next to mine of which nothing is new.
    let mut window = Window {
        state: ChangeState::new(),
        revision: 1,
    };
    window.state.handle(workspace_of(&alone));
    window.hears_on(&widgets, snapshot(one_new()));
    window.hears_on(&gadgets, snapshot(nothing_new()));
    window.does(go_to("c.rs"));
    assert_eq!(window.at(), "c.rs");
    window.state.handle(workspace_of(&both));
    assert_eq!(
        (window.at(), window.marks().shows),
        ("gadgets/c.rs", Shows::All)
    );

    // One leaves that was still being compared, and I may have read a file until then.
    for (goes_to, at, shows) in [
        (Some("gadgets/c.rs"), "c.rs", Shows::All),
        (Some("gadgets/b.rs"), "b.rs", Shows::All),
        (None, "b.rs", Shows::New),
    ] {
        let since = [one_new(), SinceSeen::Comparing];
        let (mut window, _) = two_repositories(DiffScope::OneFile, since);
        assert_eq!(window.marks().shows, Shows::All, "it is not known yet");
        if let Some(path) = goes_to {
            window.does(go_to(path));
        }
        window.state.handle(workspace_of(&alone));
        assert!(window.at().ends_with(at), "{} for {goes_to:?}", window.at());
        assert_eq!(window.marks().shows, shows, "{goes_to:?}");
    }
}

#[test]
fn a_file_with_a_stamp_that_was_not_sent_is_listed_among_the_new_ones() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs", "c.rs"]));
    assert_eq!(window.listed(), ["b.rs", "c.rs"]);
    let sent = || Stands::Sent { message: None };

    window.has_threads(vec![
        stamp(1, "a.rs", Stands::NotSent),
        stamp(2, "b.rs", Stands::NotSent),
        stamp(3, "d.rs", sent()),
    ]);
    assert_eq!(
        (window.at(), window.listed()),
        ("b.rs", vec!["a.rs", "b.rs", "c.rs"])
    );
    assert_eq!(window.marks().new, Some(2), "that makes it no new one");
    window.does(go_to("a.rs"));
    let head = window.files().code.head().expect("a file");
    assert!(head.nth.is_none() && !head.stands.is_new);
    assert_eq!(window.kept(), ["a.rs"], "and the tree says why it is there");
    window.does(ChangeCommand::Show { shows: Shows::All });
    assert_eq!(window.kept(), [""; 0], "every file is, so none needs a why");
    window.does(ChangeCommand::Show { shows: Shows::New });

    window.is_marked(HEAD, compared(&FILES, &["b.rs", "c.rs"]), &["b.rs"]);
    assert_eq!(
        window.listed(),
        ["a.rs", "b.rs", "c.rs"],
        "with other marks too"
    );
    window.has_threads(vec![stamp(1, "a.rs", Stands::OnItsWay)]);
    assert_eq!(
        window.listed(),
        ["a.rs", "b.rs", "c.rs"],
        "nor is it sent yet"
    );

    window.has_threads(vec![stamp(1, "a.rs", sent())]);
    assert_eq!(
        (window.at(), window.listed()),
        ("a.rs", FILES.to_vec()),
        "I read it, so it stays"
    );
    window.does(go_to("b.rs"));
    window.does(ChangeCommand::Show { shows: Shows::New });
    assert_eq!(window.listed(), ["b.rs", "c.rs"]);
}

#[test]
fn a_file_is_kept_for_its_stamp_also_when_every_other_one_is_new() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs", "c.rs", "d.rs"]));
    window.has_threads(vec![stamp(1, "a.rs", Stands::NotSent)]);
    assert_eq!(
        (window.marks().new, window.listed()),
        (Some(3), FILES.to_vec())
    );
    assert_eq!(window.kept(), ["a.rs"]);
}

#[test]
fn a_change_with_a_stamp_before_its_first_new_file_opens_on_the_new_file() {
    let with = |stamped: &[ThreadNow]| {
        let mut message = snapshot(compared(&FILES, &["c.rs"]));
        if let StreamMessage::Snapshot(snapshot) = &mut message {
            snapshot.state.threads = Threads::Ready {
                threads: stamped.to_vec(),
            };
        }
        message
    };
    let stamped = with(&[stamp(1, "a.rs", Stands::NotSent)]);
    let mut window = Window {
        state: ChangeState::new(),
        revision: 1,
    };
    // It is there before the row is shown, and comes after that.
    window.hears(stamped.clone());
    window.show("worktree:/work/widgets");
    assert_eq!(
        (window.at(), window.listed()),
        ("c.rs", vec!["a.rs", "c.rs"])
    );

    let mut window = Window {
        state: ChangeState::new(),
        revision: 1,
    };
    window.show("worktree:/work/widgets");
    window.hears(stamped);
    assert_eq!(
        (window.at(), window.listed()),
        ("c.rs", vec!["a.rs", "c.rs"])
    );
}

#[test]
fn choosing_a_stamp_in_a_file_that_is_not_new_lists_that_file_and_goes_there() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs"]));
    let sent = Stands::Sent { message: None };
    window.has_threads(vec![
        stamp(1, "b.rs", Stands::NotSent),
        stamp(2, "d.rs", sent),
    ]);
    assert_eq!(window.listed(), ["b.rs"]);

    window.does(ChangeCommand::InTheList(ListCommand::Toggle));
    let list = window.state.stamps().list.as_ref().expect("it is open");
    assert_eq!(list.rows.len(), 2, "it has the stamps of every file");
    let at = ListAt::Thread {
        change: change(),
        thread: 2,
    };
    let events = window.does(ChangeCommand::InTheList(ListCommand::ChooseAt(at)));

    let is_said = |event: &ChangeEvent| matches!(event, ChangeEvent::Say(_));
    assert!(!events.iter().any(is_said), "{events:?}");
    assert_eq!((window.at(), window.listed()), ("d.rs", FILES.to_vec()));
    assert!(window.files().selection.is_some(), "its code is selected");
}

#[test]
fn files_that_left_the_change_are_named() {
    let mut window = Window::opened_at(SinceSeen::Comparing);
    let since = SinceSeen::Compared {
        files: vec![FileSince::Same; 4],
        left: vec!["gone.rs".to_owned()],
    };
    window.is_marked(HEAD, since, &[]);
    assert_eq!(window.marks().left, [FilePath::new("gone.rs")]);
    assert_eq!(
        window.marks().note,
        None,
        "a file that left is something new"
    );
}

#[test]
fn r_says_that_i_have_seen_what_is_on_the_screen_also_when_nothing_of_it_is_new() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs"]));
    assert_eq!(asked(&window.presses("r")), [&seen(HEAD)]);
    window.is_done();
    window.is_done();

    window.is_marked(HEAD, compared(&FILES, &[]), &[]);
    assert_eq!((window.at(), window.listed()), ("b.rs", FILES.to_vec()));

    // A push that changes nothing of the diff: the mark is still on the head before it.
    let pushed = files_at(NEXT_HEAD, &FILES, compared(&FILES, &[]));
    window.hears_of(ContentChange::FilesChanged(pushed));
    assert_eq!(asked(&window.presses("r")), [&seen(NEXT_HEAD)]);
}

#[test]
fn r_marks_as_read_what_i_have_seen_right_after_review_has_the_seen_mark() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs"]));
    window.counts_as(ReadState::Unread { new: Some(2) });
    assert_eq!(asked(&window.presses("r")), [&seen(HEAD)]);
    assert_eq!(asked(&window.presses("v")), Vec::<&ChangeMark>::new());

    assert_eq!(asked(&window.is_done()), [&read(HEAD)]);
    assert_eq!(asked(&window.is_done()), [&viewed("b.rs")]);
    window.is_done();

    // Pressed again it sets, and takes nothing back.
    window.counts_as(ReadState::Read);
    assert_eq!(asked(&window.presses("r")), [&seen(HEAD)]);
    // The stream may have said that before I took the read mark back.
    assert_eq!(asked(&window.is_done()), [&read(HEAD)]);
}

#[test]
fn what_review_does_not_mark_as_seen_is_not_marked_as_read() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs"]));
    window.counts_as(ReadState::Unread { new: None });
    window.presses("r");

    let head = HEAD.to_owned();
    let refused = NotMarked::NotSeen(MarkSeenError::NotHeld { head });
    let events = window.state.handle(ChangeInput::Marked(Err(refused)));

    assert_eq!(asked(&events), Vec::<&ChangeMark>::new());
}

#[test]
fn a_change_that_was_marked_as_seen_and_not_as_read_says_so() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs"]));
    window.presses("r");
    window.is_done();

    let ChangeRef { repository, branch } = change();
    let refused = NotMarked::NotRead(MarkError::UnknownChange { repository, branch });
    let events = window.state.handle(ChangeInput::Marked(Err(refused)));

    let toast = events.iter().find_map(|event| match event {
        ChangeEvent::Say(toast) => Some(toast),
        _ => None,
    });
    let toast = toast.expect("a toast says it");
    assert_eq!(toast.title, "Marked as seen, but still unread");
}

#[test]
fn v_marks_the_file_i_am_at_as_viewed_and_takes_that_back() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs"]));
    assert_eq!(asked(&window.presses("v")), [&viewed("b.rs")]);

    window.is_marked(HEAD, compared(&FILES, &["b.rs"]), &["b.rs"]);
    window.is_done();
    assert_eq!(window.marks().viewed, 1);
    let head = window.files().code.head().expect("a file");
    assert!(head.stands.is_viewed && head.stands.is_new);
    assert_eq!(window.listed(), ["b.rs"], "it stays among the new ones");
    assert_eq!(asked(&window.presses("v")), [&not_viewed("b.rs")]);
}

#[test]
fn two_quick_presses_of_v_mark_and_take_back() {
    // The second one comes before the answer, or after it and before the stream says the mark.
    for is_answered_between in [false, true] {
        let mut window = Window::opened_at(compared(&FILES, &["b.rs"]));
        assert_eq!(asked(&window.presses("v")), [&viewed("b.rs")]);
        let events = match is_answered_between {
            true => {
                window.is_done();
                window.presses("v")
            }
            false => {
                let events = window.presses("v");
                assert_eq!(asked(&events), Vec::<&ChangeMark>::new());
                window.is_done()
            }
        };
        assert_eq!(asked(&events), [&not_viewed("b.rs")]);
    }
}

fn seen(head: &str) -> ChangeMark {
    let ChangeRef { repository, branch } = change();
    ChangeMark::Seen(MarkSeen {
        repository,
        branch,
        head: head.to_owned(),
        base: BASE.to_owned(),
    })
}

fn read(head: &str) -> ChangeMark {
    let ChangeRef { repository, branch } = change();
    ChangeMark::Read(MarkRead {
        repository,
        branch,
        head: head.to_owned(),
        moves: MarkMoves::Forward,
    })
}

fn viewed(path: &str) -> ChangeMark {
    let ChangeRef { repository, branch } = change();
    ChangeMark::Viewed(MarkViewed {
        repository,
        branch,
        head: HEAD.to_owned(),
        base: BASE.to_owned(),
        path: path.to_owned(),
    })
}

fn not_viewed(path: &str) -> ChangeMark {
    let ChangeRef { repository, branch } = change();
    ChangeMark::NotViewed(UnmarkViewed {
        repository,
        branch,
        path: path.to_owned(),
    })
}

#[test]
fn a_mark_that_review_refuses_is_said() {
    let mut window = Window::opened_at(SinceSeen::NeverSeen);
    let head = HEAD.to_owned();
    let refused = NotMarked::NotSeen(MarkSeenError::NotHeld { head });
    let events = window.state.handle(ChangeInput::Marked(Err(refused)));
    assert!(
        matches!(events.as_slice(), [ChangeEvent::Say(_)]),
        "{events:?}"
    );
}

#[test]
fn every_line_that_the_fixtures_call_new_is_one_that_its_change_adds_or_removes() {
    for fixture in fixtures::changes() {
        let Some(marked) = fixture.marked else {
            continue;
        };
        let StreamMessage::Change(Change {
            change: ContentChange::FilesMarked(FilesMarked { marks, .. }),
            ..
        }) = &marked
        else {
            panic!("it says how I stand with the files");
        };
        let SinceSeen::Compared { files, .. } = &marks.since else {
            panic!("it says what is new");
        };
        let of_file = |file: &FileSince| match file {
            FileSince::Same => 0,
            FileSince::New { added, removed } => {
                added.iter().chain(removed).map(|run| run.count).sum()
            }
        };
        let told: u32 = files.iter().map(of_file).sum();

        let mut window = Window {
            state: ChangeState::new(),
            revision: 1,
        };
        for input in [
            ChangeInput::Show {
                subject: Subject::one(RowId::new("a row"), fixture.change.clone()),
                by: SelectedBy::Me,
            },
            ChangeInput::Content {
                change: fixture.change.clone(),
                message: Box::new(fixture.message),
            },
            ChangeInput::Content {
                change: fixture.change.clone(),
                message: Box::new(marked),
            },
        ] {
            window.state.handle(input);
        }
        let paths: Vec<String> = window.listed().into_iter().map(str::to_owned).collect();
        let mut drawn = 0;
        for path in paths {
            window.does(go_to(&path));
            drawn += window.new_lines().len();
        }
        assert_eq!(drawn, told as usize, "{}", fixture.change);
    }
}

#[test]
fn an_undo_of_a_mark_that_can_be_tried_again_says_so() {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs"]));
    let [operation, other] = [not_viewed("b.rs"), viewed("b.rs")]
        .map(|mark| Operation::Mark(Box::new(Marks { mark, then: None })));
    let path = "b.rs".to_owned();
    for (nth, why, tries_again) in [
        (1, MarkViewedError::NoFiles, true),
        (1, MarkViewedError::NoFiles, false),
        (2, MarkViewedError::NoFiles, true),
        (3, MarkViewedError::NoSuchFile { path }, false),
    ] {
        window.state.handle(ChangeInput::Sets(Box::new(Sends {
            step: StepId::new("marks", nth),
            goes: Goes::Back,
            operation: operation.clone(),
            other: other.clone(),
        })));
        let refused = NotMarked::NotViewed(why);
        let events = window.state.handle(ChangeInput::Marked(Err(refused)));
        let toast = events.iter().find_map(|event| match event {
            ChangeEvent::Say(toast) => Some(toast),
            _ => None,
        });
        let toast = toast.expect("I am told");
        assert_eq!(toast.title, "It was not taken back");
        let says_so = toast.reason.ends_with(" ⌘Z tries it once more.");
        assert_eq!(says_so, tries_again, "{toast:?}");
    }
}

/// I chose that changes open on `opens_on`, and come to another row and back.
fn coming_back_with(opens_on: OpensOn) -> Window {
    let mut window = Window::opened_at(compared(&FILES, &["b.rs", "d.rs"]));
    window.does(ChangeCommand::OpenChangesOn { opens_on });
    assert!(window.state.overview().is_none(), "this one stays as it is");
    assert_eq!(window.marks().shows, Shows::New);
    window.show("worktree:/work/another");
    window
}

#[test]
fn a_change_opens_on_all_its_files_when_i_chose_that() {
    let mut window = coming_back_with(OpensOn::AllFiles);
    assert_eq!((window.at(), window.listed()), ("a.rs", FILES.to_vec()));
    assert_eq!(window.marks().shows, Shows::All);
    assert!(window.state.overview().is_none());

    // What is new is said again, and changes nothing of it.
    window.is_marked(HEAD, compared(&FILES, &["d.rs"]), &[]);
    assert_eq!((window.at(), window.listed()), ("a.rs", FILES.to_vec()));
    window.does(ChangeCommand::Show { shows: Shows::New });
    assert_eq!(window.listed(), ["a.rs", "d.rs"][1..]);
}

#[test]
fn a_change_opens_on_its_overview_when_i_chose_that_with_the_new_files_under_it() {
    let mut window = coming_back_with(OpensOn::Overview);
    assert!(window.state.overview().is_some());
    window.does(ChangeCommand::LeaveTheOverview);
    assert!(window.state.overview().is_none());
    assert_eq!(window.listed(), ["b.rs", "d.rs"]);
    assert_eq!(window.at(), "b.rs");

    let events = window.state.handle(ChangeInput::Show {
        subject: Subject::one(RowId::new("worktree:/work/widgets"), change()),
        by: SelectedBy::Me,
    });
    assert!(window.state.overview().is_some());
    let takes_the_keys = events.contains(&ChangeEvent::OverviewOpened);
    assert!(!takes_the_keys, "I may be going through the list");
    assert_eq!(window.does(ChangeCommand::ToggleOverview), []);
    let opened = window.does(ChangeCommand::ToggleOverview);
    assert!(opened.contains(&ChangeEvent::OverviewOpened));
}

#[test]
fn a_change_without_a_pull_request_opens_on_its_files_when_that_is_known_as_it_opens() {
    let mut window = coming_back_with(OpensOn::Overview);
    let has_none = ChangeInput::WithoutPullRequest(vec![change()]);
    window.state.handle(has_none.clone());
    assert!(window.state.overview().is_some(), "it is open already");

    window.show("worktree:/work/widgets");
    assert!(window.state.overview().is_none());
    assert_eq!(window.at(), "b.rs");

    let not_known = ChangeInput::WithoutPullRequest(Vec::new());
    window.state.handle(not_known);
    window.show("worktree:/work/another");
    window.state.handle(has_none);
    assert!(window.state.overview().is_some(), "nothing jumps after");
}
