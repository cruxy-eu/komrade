//! The files of the shown row and the diff of the file I am at, driven as the app drives the state.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_change::{
    About, AllFiles, AllFilesRow, COMMANDS, ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage,
    ChangeOptions, ChangeState, ChangeView, Code, CodeCell, CodePoint, CodeRow, DiffScope,
    DiffStyle, DiffView, FetchFailure, FileStands, FileStatus, FileView, FilesView, Fold,
    FolderPath, HEAD_ROWS, HIGHLIGHTED_UP_TO_LINES, Layout, LineKind, LineRange, Missing, NoFiles,
    Part, Place, Press, SPLIT_FROM_COLUMNS, Side, Subject, Syntax, TreeRow, fixtures,
};
use komrade_hq_shell::{
    Attention, ChangeRef, FilePath, Focus, Page, RowId, SelectedBy, Then, Zoom, command_for,
};
use komrade_review_api::{
    ChangeContent, ChangeFiles, ChangeSummary, ChangedFile, Checks, Concern, ContentChange,
    FileMarks, FilesAtHead, FilesMarked, HeadAt, Heads, PullRequest, ReadState,
};

const GREETING_ROW: &str = "worktree:/work/acme/widgets/greeting";
const FAREWELL_ROW: &str = "worktree:/work/acme/widgets/farewell";
const SCRATCH_ROW: &str = "worktree:/work/acme/widgets/scratch";

const README: &str = "README.md";
const GREETING: &str = "src/greeting.rs";
const FAREWELL: &str = "src/farewell.rs";
const GREETING_TEST: &str = "tests/greeting.rs";

/// A change of four files: one at the root, two in `src` with a file of `tests` between them in the patch.
/// `src/greeting.rs` has one line replaced by two, and `src/farewell.rs` is new.
const GREETING_PATCH: &str = "\
diff --git a/README.md b/README.md
--- a/README.md
+++ b/README.md
@@ -1 +1 @@
-# Greetings
+# Greetings, and farewells
diff --git a/src/greeting.rs b/src/greeting.rs
--- a/src/greeting.rs
+++ b/src/greeting.rs
@@ -4,3 +4,4 @@ fn greeting() -> String {
     let name = \"world\";
-    format!(\"hello {name}\")
+    let greeting = \"good morning\";
+    format!(\"{greeting} {name}\")
 }
diff --git a/tests/greeting.rs b/tests/greeting.rs
--- a/tests/greeting.rs
+++ b/tests/greeting.rs
@@ -1,2 +1,2 @@
 #[test]
-fn greets() {}
+fn greets_in_the_morning() {}
diff --git a/src/farewell.rs b/src/farewell.rs
new file mode 100644
--- /dev/null
+++ b/src/farewell.rs
@@ -0,0 +1,2 @@
+fn farewell() {}
+fn wave() {}
";

/// A change of one file.
const FAREWELL_PATCH: &str = "\
diff --git a/src/farewell.rs b/src/farewell.rs
--- a/src/farewell.rs
+++ b/src/farewell.rs
@@ -1 +1 @@
-fn farewell() {}
+fn goodbye() {}
";

const NAME_LINE: &str = "    let name = \"world\";";
const HELLO_LINE: &str = "    format!(\"hello {name}\")";
const MORNING_LINE: &str = "    let greeting = \"good morning\";";
const FORMAT_LINE: &str = "    format!(\"{greeting} {name}\")";
const END_LINE: &str = "}";

/// A width at which nothing is wide: one column short of where a diff splits.
const NARROW: u32 = SPLIT_FROM_COLUMNS - 1;

/// The change that the row `row` names. These tests name a change after its row, so each row has its own.
fn change_of(row: &str) -> ChangeRef {
    ChangeRef {
        repository: "example.com/acme/widgets".parse().unwrap(),
        branch: row.to_owned(),
    }
}

/// A row that names a change, as the rest of the app names it.
fn naming_a_change(row: &str) -> Subject {
    Subject::one(RowId::new(row), change_of(row))
}

/// What a test says a change does to its files: its diff.
struct ChangedFiles {
    patch: String,
}

/// The run of the daemon of every message.
fn run() -> RunId {
    RunId::from_random_bits(7)
}

/// The files of a change whose diff is `patch`, as review says them: at a head that is this diff's alone.
/// The whole diff travels as the patch of one file, which reads as its files do one after the other.
fn ready(patch: &str) -> ChangeFiles {
    let mut hasher = DefaultHasher::new();
    patch.hash(&mut hasher);
    ChangeFiles::Ready(FilesAtHead {
        fetched_at: None,
        head: format!("{:040x}", hasher.finish()),
        base: "0".repeat(40),
        commits: Vec::new(),
        files: vec![ChangedFile {
            path: "the whole diff".to_owned(),
            old_path: None,
            status: komrade_review_api::FileStatus::Modified,
            binary: false,
            added: 0,
            removed: 0,
            patch: patch.to_owned(),
        }],
        marks: FileMarks::default(),
    })
}

/// The first message of the stream of a change whose files stand as `files`.
fn snapshot(files: ChangeFiles) -> ChangeMessage {
    StreamMessage::Snapshot(Snapshot {
        run: run(),
        revision: Revision::new(1),
        state: ChangeContent {
            files,
            ..ChangeContent::default()
        },
    })
}

/// A later message of the stream of a change: what one part of it is now.
fn changed_at(revision: u64, change: ContentChange) -> ChangeMessage {
    StreamMessage::Change(Change {
        revision: Revision::new(revision),
        change,
    })
}

/// The stream of the change of `row` brought `message`.
fn heard(change: &mut ChangeState, row: &str, message: ChangeMessage) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Content {
        change: change_of(row),
        message: Box::new(message),
    })
}

/// A window that shows `subject`, and was told nothing of any row.
fn showing(subject: Subject) -> ChangeState {
    let mut change = ChangeState::new();
    show(&mut change, subject);
    change
}

fn show(change: &mut ChangeState, subject: Subject) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Show {
        subject,
        by: SelectedBy::Me,
    })
}

fn changed(patch: &str) -> ChangedFiles {
    ChangedFiles {
        patch: patch.to_owned(),
    }
}

/// A window that shows a row that names the change of `fixture`, with what the fixture says of it taken in.
fn showing_the_fixture(fixture: fixtures::FixtureChange) -> ChangeState {
    let mut change = showing(Subject::one(
        RowId::new(fixture.change.to_string()),
        fixture.change.clone(),
    ));
    change.handle(ChangeInput::Content {
        change: fixture.change.clone(),
        message: Box::new(fixture.message),
    });
    if let Some(marked) = fixture.marked {
        change.handle(ChangeInput::Content {
            change: fixture.change,
            message: Box::new(marked),
        });
    }
    change
}

/// A window that shows the greeting, with its four files said, and those of the farewell.
fn at_the_greeting() -> ChangeState {
    let mut change = showing(naming_a_change(GREETING_ROW));
    said(&mut change, GREETING_ROW, changed(GREETING_PATCH));
    said(&mut change, FAREWELL_ROW, changed(FAREWELL_PATCH));
    change
}

/// Review said what the change of `row` does to its files, in the first message of its stream.
fn said(change: &mut ChangeState, row: &str, files: ChangedFiles) -> Vec<ChangeEvent> {
    heard(change, row, snapshot(ready(&files.patch)))
}

fn command(change: &mut ChangeState, command: ChangeCommand) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Command(command))
}

fn resized(change: &mut ChangeState, columns: u32) {
    change.handle(ChangeInput::CodeResized { columns });
}

fn files(change: &ChangeState) -> FilesView {
    match change.view() {
        ChangeView::Files(files) => (**files).clone(),
        other => panic!("the files of the shown row, and not {other:?}"),
    }
}

/// The path of the file I am at.
fn at(change: &ChangeState) -> String {
    files(change)
        .code
        .file()
        .cloned()
        .expect("a file I am at")
        .head
        .path
        .to_string()
}

fn layout(change: &ChangeState) -> Layout {
    files(change)
        .code
        .file()
        .cloned()
        .expect("a file I am at")
        .layout
}

fn file_rows(files: &FilesView) -> Vec<&FileView> {
    files
        .tree
        .rows
        .iter()
        .filter_map(|row| match row {
            TreeRow::File(file) => Some(file),
            TreeRow::Folder(_) | TreeRow::Unchanged(_) => None,
        })
        .collect()
}

fn cell(number: u32, kind: LineKind, text: &str) -> CodeCell {
    CodeCell {
        number,
        kind,
        unseen: false,
        text: text.into(),
    }
}

fn unchanged(old: u32, new: u32, text: &str) -> CodeRow {
    CodeRow {
        old: Some(cell(old, LineKind::Context, text)),
        new: Some(cell(new, LineKind::Context, text)),
    }
}

#[test]
fn a_window_with_no_row_selected_shows_no_change() {
    let change = ChangeState::new();

    assert_eq!(*change.view(), ChangeView::NoSelection);
}

#[test]
fn a_row_that_names_no_branch_names_no_change() {
    let change = showing(Subject::Row {
        row: RowId::new(SCRATCH_ROW),
    });

    assert_eq!(*change.view(), ChangeView::NoBranch);
}

#[test]
fn a_change_says_how_its_files_stand_until_they_are_there() {
    let mut change = showing(naming_a_change(GREETING_ROW));
    let head = || "1".repeat(40);

    heard(
        &mut change,
        GREETING_ROW,
        snapshot(ChangeFiles::NoPullRequest),
    );
    assert_eq!(*change.view(), ChangeView::NoPullRequest);

    let fetching = ContentChange::FilesChanged(ChangeFiles::Fetching { head: head() });
    heard(&mut change, GREETING_ROW, changed_at(2, fetching));
    assert_eq!(*change.view(), ChangeView::Fetching);

    let unreachable = ContentChange::FilesChanged(ChangeFiles::Unavailable {
        head: head(),
        reason: FetchFailure::Unreachable,
    });
    heard(&mut change, GREETING_ROW, changed_at(3, unreachable));
    assert_eq!(
        *change.view(),
        ChangeView::Unavailable(FetchFailure::Unreachable)
    );

    let there = ContentChange::FilesChanged(ready(GREETING_PATCH));
    heard(&mut change, GREETING_ROW, changed_at(4, there));
    assert_eq!(files(&change).count, 4);
}

#[test]
fn a_branch_that_nobody_says_the_base_of_has_nothing_to_be_compared_with_until_one_is_said() {
    let mut change = showing(naming_a_change(GREETING_ROW));
    let without_base = || ChangeFiles::NoBase {
        head: "1".repeat(40),
    };

    heard(&mut change, GREETING_ROW, snapshot(without_base()));
    assert_eq!(*change.view(), ChangeView::NoBase);
    let head = change.head().expect("a change I am at");
    assert_eq!(head.about, About::NoPullRequest { base: None });
    assert_eq!(head.fetched_at, None);

    let there = ContentChange::FilesChanged(ready(GREETING_PATCH));
    heard(&mut change, GREETING_ROW, changed_at(2, there));
    assert_eq!(files(&change).count, 4);

    let no_more = ContentChange::FilesChanged(without_base());
    heard(&mut change, GREETING_ROW, changed_at(3, no_more));
    assert_eq!(*change.view(), ChangeView::NoBase);
}

/// The files of `patch` as they were fetched from the checkout of the change at `at`, or as they were pushed.
fn fetched(patch: &str, at: Option<&str>) -> FilesAtHead {
    match ready(patch) {
        ChangeFiles::Ready(files) => FilesAtHead {
            fetched_at: at.map(|at| at.parse().unwrap()),
            ..files
        },
        other => panic!("files, and not {other:?}"),
    }
}

/// How I stand with `files` now, which says too when they were fetched.
fn marks_of(files: FilesAtHead) -> ContentChange {
    ContentChange::FilesMarked(FilesMarked {
        head: files.head,
        base: files.base,
        fetched_at: files.fetched_at,
        marks: files.marks,
    })
}

#[test]
fn the_head_says_when_the_files_were_fetched_from_here_and_a_refresh_moves_that_alone() {
    const TWO: Option<&str> = Some("2026-01-01T14:02:00Z");
    const THREE: Option<&str> = Some("2026-01-01T15:10:00Z");
    let mut change = showing(naming_a_change(GREETING_ROW));
    let as_of = |change: &ChangeState| change.head().and_then(|head| head.fetched_at);
    let moment = |at: Option<&str>| at.map(|at| at.parse().unwrap());

    let first = ChangeFiles::Ready(fetched(GREETING_PATCH, TWO));
    heard(&mut change, GREETING_ROW, snapshot(first));
    assert_eq!(as_of(&change), moment(TWO));
    let before = files(&change);

    // It finds the same files, and says so without them or with them.
    let marked = marks_of(fetched(GREETING_PATCH, THREE));
    heard(&mut change, GREETING_ROW, changed_at(2, marked));
    assert_eq!(as_of(&change), moment(THREE));
    let again = ChangeFiles::Ready(fetched(GREETING_PATCH, TWO));
    let again = ContentChange::FilesChanged(again);
    heard(&mut change, GREETING_ROW, changed_at(3, again));
    assert_eq!(as_of(&change), moment(TWO));
    assert_eq!(files(&change), before);

    // What is said of other files is no moment of these.
    let of_another = marks_of(fetched(FAREWELL_PATCH, THREE));
    heard(&mut change, GREETING_ROW, changed_at(4, of_another));
    assert_eq!(as_of(&change), moment(TWO));

    // The files that were pushed are as old as what the forge said, which the list says.
    let pushed = ChangeFiles::Ready(fetched(FAREWELL_PATCH, None));
    let pushed = ContentChange::FilesChanged(pushed);
    heard(&mut change, GREETING_ROW, changed_at(5, pushed));
    assert_eq!(as_of(&change), None);
}

#[test]
fn each_repository_of_a_workspace_says_the_moment_of_its_own_files() {
    const TWO: &str = "2026-01-01T14:02:00Z";
    let mut change = showing_the_workspace(every_file(), "gizmos");

    let moment = marks_of(fetched(FAREWELL_PATCH, Some(TWO)));
    change.handle(ChangeInput::Content {
        change: change_in("widgets"),
        message: Box::new(changed_at(2, moment)),
    });

    let files = files(&change);
    let moments: Vec<_> = files.parts.iter().map(|it| it.head.fetched_at).collect();
    assert_eq!(moments, [None, None, Some(TWO.parse().unwrap())]);
}

#[test]
fn a_message_that_is_not_later_than_what_is_held_is_left_out_and_so_is_one_before_any_snapshot() {
    let mut change = showing(naming_a_change(GREETING_ROW));
    let fetching = || {
        ContentChange::FilesChanged(ChangeFiles::Fetching {
            head: "1".repeat(40),
        })
    };

    heard(&mut change, GREETING_ROW, changed_at(5, fetching()));
    assert_eq!(*change.view(), ChangeView::Waiting);

    heard(&mut change, GREETING_ROW, snapshot(ready(GREETING_PATCH)));
    heard(&mut change, GREETING_ROW, changed_at(1, fetching()));
    assert_eq!(files(&change).count, 4);

    // What the inbox says of the change is no part of its files.
    let summary = ContentChange::PullRequestChanged(Box::default());
    heard(&mut change, GREETING_ROW, changed_at(2, summary));
    assert_eq!(files(&change).count, 4);
}

#[test]
fn a_change_that_left_holds_nothing_until_its_stream_says_it_again() {
    let mut change = at_the_greeting();

    heard(
        &mut change,
        GREETING_ROW,
        changed_at(2, ContentChange::Left),
    );
    assert_eq!(*change.view(), ChangeView::Waiting);

    let back = ContentChange::FilesChanged(ready(GREETING_PATCH));
    heard(&mut change, GREETING_ROW, changed_at(3, back));
    assert_eq!(files(&change).count, 4);
}

#[test]
fn a_change_that_left_the_inbox_and_is_back_while_i_look_at_it_is_held_when_i_go() {
    let mut change = ChangeState::new();
    show(&mut change, workspace_of(&["gizmos"], None));
    said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    change.handle(ChangeInput::Gone(vec![change_in("gizmos")]));
    said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));

    show(&mut change, workspace_of(&["widgets"], None));
    show(&mut change, workspace_of(&["gizmos"], None));
    let is_drawn = matches!(change.view(), ChangeView::Files(files) if files.count > 0);
    assert!(is_drawn, "it is there at once");
}

#[test]
fn a_change_whose_stream_says_that_it_left_is_not_back() {
    let mut change = ChangeState::new();
    show(&mut change, workspace_of(&["gizmos"], None));
    said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    change.handle(ChangeInput::Gone(vec![change_in("gizmos")]));
    change.handle(ChangeInput::Content {
        change: change_in("gizmos"),
        message: Box::new(changed_at(2, ContentChange::Left)),
    });

    show(&mut change, workspace_of(&["widgets"], None));
    show(&mut change, workspace_of(&["gizmos"], None));
    assert_eq!(*change.view(), ChangeView::Waiting);
}

#[test]
fn the_files_of_a_head_that_is_held_are_not_read_again_when_its_stream_opens_again() {
    let mut change = at_the_greeting();
    go_to(&mut change, GREETING);
    let before = diff(&change);

    // The window looked elsewhere and came back: the stream of the change starts over, with the same head.
    let events = heard(&mut change, GREETING_ROW, snapshot(ready(GREETING_PATCH)));

    assert_eq!(events, []);
    assert_eq!(
        diff(&change),
        before,
        "the diff that is drawn is the same one"
    );
}

#[test]
fn what_a_change_holds_stays_while_another_row_is_shown_and_is_there_at_once_after() {
    let mut change = at_the_greeting();

    show(&mut change, naming_a_change(FAREWELL_ROW));
    assert_eq!(files(&change).count, 1);
    show(&mut change, naming_a_change(GREETING_ROW));

    assert_eq!(files(&change).count, 4);
}

#[test]
fn a_row_whose_files_nothing_said_yet_is_waiting() {
    let change = showing(naming_a_change(GREETING_ROW));

    assert_eq!(*change.view(), ChangeView::Waiting);
}

#[test]
fn what_is_no_patch_is_unreadable() {
    let mut change = showing(naming_a_change(GREETING_ROW));

    said(
        &mut change,
        GREETING_ROW,
        changed("@@ -1 +1 @@\n-a hunk of no file\n+at all\n"),
    );

    assert_eq!(*change.view(), ChangeView::Unreadable);
}

#[test]
fn what_is_said_of_another_row_does_not_show_under_the_shown_one() {
    let mut change = showing(naming_a_change(GREETING_ROW));

    said(&mut change, FAREWELL_ROW, changed(FAREWELL_PATCH));

    assert_eq!(*change.view(), ChangeView::Waiting);
}

#[test]
fn files_are_listed_under_their_folders_in_the_order_the_patch_first_names_each() {
    let change = at_the_greeting();

    let files = files(&change);

    let listed: Vec<(usize, &str)> = files
        .tree
        .rows
        .iter()
        .map(|row| match row {
            TreeRow::File(file) => (file.depth, file.path.as_str()),
            TreeRow::Folder(folder) => (folder.depth, folder.path.as_str()),
            TreeRow::Unchanged(file) => (file.depth, file.path.as_str()),
        })
        .collect();
    assert_eq!(
        listed,
        [
            (0, README),
            (0, "src"),
            (1, GREETING),
            (1, FAREWELL),
            (0, "tests"),
            (1, GREETING_TEST),
        ]
    );
}

#[test]
fn a_file_is_listed_with_its_name_its_status_and_the_lines_it_gains_and_loses() {
    let change = at_the_greeting();

    let files = files(&change);

    assert_eq!(
        file_rows(&files),
        [
            &FileView {
                path: FilePath::new(README),
                path_in_repository: FilePath::new(README),
                name: "README.md".to_owned(),
                depth: 0,
                status: FileStatus::Modified,
                added: 1,
                removed: 1,
                stands: FileStands::default(),
                generated: false,
            },
            &FileView {
                path: FilePath::new(GREETING),
                path_in_repository: FilePath::new(GREETING),
                name: "greeting.rs".to_owned(),
                depth: 1,
                status: FileStatus::Modified,
                added: 2,
                removed: 1,
                stands: FileStands::default(),
                generated: false,
            },
            &FileView {
                path: FilePath::new(FAREWELL),
                path_in_repository: FilePath::new(FAREWELL),
                name: "farewell.rs".to_owned(),
                depth: 1,
                status: FileStatus::Added,
                added: 2,
                removed: 0,
                stands: FileStands::default(),
                generated: false,
            },
            &FileView {
                path: FilePath::new(GREETING_TEST),
                path_in_repository: FilePath::new(GREETING_TEST),
                name: "greeting.rs".to_owned(),
                depth: 1,
                status: FileStatus::Modified,
                added: 1,
                removed: 1,
                stands: FileStands::default(),
                generated: false,
            },
        ]
    );
    assert_eq!((files.count, files.added, files.removed), (4, 6, 3));
}

#[test]
fn a_change_with_no_file_has_no_diff() {
    let mut change = showing(naming_a_change(GREETING_ROW));

    said(&mut change, GREETING_ROW, changed(""));

    let files = files(&change);
    assert_eq!(files.count, 0);
    assert_eq!(*files.tree.rows, []);
    assert_eq!(files.at, None);
    assert_eq!(files.code, Code::NoFile);
}

#[test]
fn a_row_opens_on_its_first_file() {
    let change = at_the_greeting();

    assert_eq!(at(&change), README);
}

/// The caps of the keys of what can be done now, in the order of the table.
fn caps(change: &ChangeState) -> Vec<String> {
    let commands = change.commands().into_iter();
    commands.map(|offer| offer.right).collect()
}

/// What can be done with a file at the root whose code is at its size and has nothing selected.
const AT_THE_ROOT: [&str; 13] = [
    "⌥F", "X", "W", "⌥A", "", "R", "⇧R", "V", "⌘+", "⌘−", "⌘A", "I", "⇧T",
];

#[test]
fn the_commands_are_offered_while_the_shown_row_has_files() {
    let mut change = showing(naming_a_change(GREETING_ROW));
    let without_files = ["⌥F", "I"];
    assert_eq!(
        caps(&change),
        without_files,
        "the files hide, and the overview is there"
    );

    said(&mut change, GREETING_ROW, changed(GREETING_PATCH));
    assert_eq!(caps(&change), AT_THE_ROOT);

    command(&mut change, ChangeCommand::ZoomIn);
    assert!(caps(&change).contains(&"⌘0".to_owned()));

    said(&mut change, GREETING_ROW, changed(""));
    assert!(
        !caps(&change).contains(&"X".to_owned()),
        "a change with no file has none to fold"
    );
}

#[test]
fn display_options_have_a_line_for_each_of_the_files_and_choosing_one_goes_to_its_next_value() {
    let mut change = at_the_greeting();
    let lines = |change: &ChangeState| -> Vec<(String, String)> {
        let lines = change.offers(&Page::DISPLAY_OPTIONS).into_iter();
        lines.map(|line| (line.title, line.right)).collect()
    };
    let line = |title: &str, value: &str| (title.to_owned(), value.to_owned());
    assert_eq!(
        lines(&change),
        [
            line("Files at the side", "Shown"),
            line("Files", "One at a time"),
            line("Open a change on", "The files since my last look"),
            line("Overview", "Slides over the code"),
            line("Code size", "100%"),
        ]
    );
    assert_eq!(change.offers(&Page::EVERYTHING), []);

    for offer in change.offers(&Page::DISPLAY_OPTIONS) {
        assert_eq!(offer.then, Then::Stays);
        command(&mut change, offer.command);
    }
    assert_eq!(
        lines(&change),
        [
            line("Files at the side", "Hidden"),
            line("Files", "All, one after the other"),
            line("Open a change on", "All files"),
            line("Overview", "Replaces the code"),
            line("Code size", "110%"),
        ]
    );
}

#[test]
fn the_size_of_the_code_goes_round() {
    let mut change = at_the_greeting();
    let mut sizes = Vec::new();
    for _ in Zoom::STEPS {
        command(&mut change, ChangeCommand::ZoomRound);
        sizes.push(change.options().zoom.percent());
    }
    assert_eq!(sizes, [110, 125, 150, 175, 200, 70, 80, 90, 100]);
}

#[test]
fn the_layout_of_the_diff_is_the_other_one_each_time() {
    let mut change = at_the_greeting();
    let layout = |change: &ChangeState| diff(change).layout;
    assert_eq!(layout(&change), Layout::Unified);
    command(&mut change, ChangeCommand::ToggleLayout);
    assert_eq!(layout(&change), Layout::Split);
    command(&mut change, ChangeCommand::ToggleLayout);
    assert_eq!(layout(&change), Layout::Unified);
}

#[test]
fn coming_to_a_file_is_said_once_with_its_row() {
    let opened = |row: &str, path: &str| ChangeEvent::FileOpened {
        row: RowId::new(row),
        path: FilePath::new(path),
    };
    let mut change = showing(naming_a_change(GREETING_ROW));

    assert_eq!(
        said(&mut change, GREETING_ROW, changed(GREETING_PATCH)),
        [opened(GREETING_ROW, README)],
        "a row opens on its first file"
    );
    assert_eq!(said(&mut change, FAREWELL_ROW, changed(FAREWELL_PATCH)), []);
    let select = |path: &str| ChangeCommand::SelectFile {
        path: FilePath::new(path),
    };
    assert_eq!(
        command(&mut change, select(README)),
        [ChangeEvent::FileChosen]
    );
    assert_eq!(
        command(&mut change, select(GREETING)),
        [ChangeEvent::FileChosen, opened(GREETING_ROW, GREETING)]
    );
    assert_eq!(
        show(&mut change, naming_a_change(FAREWELL_ROW)),
        [opened(FAREWELL_ROW, FAREWELL)]
    );
    assert_eq!(show(&mut change, Subject::Nothing), []);
    assert_eq!(
        show(&mut change, naming_a_change(FAREWELL_ROW)),
        [opened(FAREWELL_ROW, FAREWELL)]
    );
}

#[test]
fn the_tree_of_a_change_is_worked_out_when_its_files_arrive_and_not_when_i_move() {
    let mut change = at_the_greeting();
    let arrived = files(&change).tree.rows;

    go_to(&mut change, GREETING);
    command(
        &mut change,
        ChangeCommand::LayOut {
            style: DiffStyle::Split,
        },
    );
    show(&mut change, naming_a_change(FAREWELL_ROW));
    show(&mut change, naming_a_change(GREETING_ROW));
    assert!(Arc::ptr_eq(&files(&change).tree.rows, &arrived));

    // The files of the same head are the same files, and the ones of another head are read.
    said(&mut change, GREETING_ROW, changed(GREETING_PATCH));
    assert!(Arc::ptr_eq(&files(&change).tree.rows, &arrived));
    said(&mut change, GREETING_ROW, changed(FAREWELL_PATCH));
    assert!(!Arc::ptr_eq(&files(&change).tree.rows, &arrived));
}

#[test]
fn a_diff_keeps_its_key_until_it_is_laid_out_again() {
    let key = |change: &ChangeState| {
        files(change)
            .code
            .file()
            .cloned()
            .expect("a file I am at")
            .key
    };
    let mut change = at_the_greeting();
    let first = key(&change);

    resized(&mut change, NARROW);
    command(
        &mut change,
        ChangeCommand::SelectFile {
            path: FilePath::new(README),
        },
    );
    show(&mut change, naming_a_change(GREETING_ROW));
    said(&mut change, FAREWELL_ROW, changed(FAREWELL_PATCH));
    assert_eq!(key(&change), first, "nothing of this changes the diff");

    go_to(&mut change, GREETING);
    let second = key(&change);
    assert_ne!(second, first, "another file");

    resized(&mut change, SPLIT_FROM_COLUMNS);
    let third = key(&change);
    assert!(third != second && third != first, "another layout");

    go_to(&mut change, README);
    assert!(
        ![first, second, third].contains(&key(&change)),
        "a key is given once"
    );
}

#[test]
fn a_file_that_is_listed_can_be_gone_to_by_its_path() {
    let mut change = at_the_greeting();

    command(
        &mut change,
        ChangeCommand::SelectFile {
            path: FilePath::new(FAREWELL),
        },
    );

    assert_eq!(at(&change), FAREWELL);
    let files = files(&change);
    let at = files.at.expect("a file I am at");
    assert!(matches!(&files.tree.rows[at], TreeRow::File(file) if file.path.as_str() == FAREWELL));
}

#[test]
fn going_to_a_file_that_the_change_does_not_have_changes_nothing() {
    let mut change = at_the_greeting();
    go_to(&mut change, GREETING);

    command(
        &mut change,
        ChangeCommand::SelectFile {
            path: FilePath::new("src/nowhere.rs"),
        },
    );

    assert_eq!(at(&change), GREETING);
}

#[test]
fn another_row_opens_on_its_own_first_file_and_so_does_the_first_one_again() {
    let mut change = at_the_greeting();
    go_to(&mut change, GREETING);
    assert_eq!(at(&change), GREETING);

    show(&mut change, naming_a_change(FAREWELL_ROW));
    assert_eq!(at(&change), FAREWELL);

    show(&mut change, naming_a_change(GREETING_ROW));
    assert_eq!(at(&change), README);
}

#[test]
fn a_diff_is_in_one_column_until_the_code_is_wide_enough_for_two() {
    let mut change = at_the_greeting();
    assert_eq!(
        layout(&change),
        Layout::Unified,
        "nobody said how wide the code is"
    );

    resized(&mut change, NARROW);
    assert_eq!(layout(&change), Layout::Unified);

    resized(&mut change, SPLIT_FROM_COLUMNS);
    assert_eq!(layout(&change), Layout::Split);

    resized(&mut change, NARROW);
    assert_eq!(layout(&change), Layout::Unified);
}

#[test]
fn a_diff_that_i_lay_out_in_two_columns_stays_so_in_narrow_code() {
    let mut change = at_the_greeting();
    resized(&mut change, NARROW);

    command(
        &mut change,
        ChangeCommand::LayOut {
            style: DiffStyle::Split,
        },
    );

    assert_eq!(layout(&change), Layout::Split);
}

#[test]
fn a_diff_that_i_lay_out_in_one_column_stays_so_in_wide_code() {
    let mut change = at_the_greeting();
    resized(&mut change, SPLIT_FROM_COLUMNS);

    command(
        &mut change,
        ChangeCommand::LayOut {
            style: DiffStyle::Unified,
        },
    );
    assert_eq!(layout(&change), Layout::Unified);

    command(
        &mut change,
        ChangeCommand::LayOut {
            style: DiffStyle::SplitWhenWide,
        },
    );
    assert_eq!(layout(&change), Layout::Split);
}

#[test]
fn the_diff_of_a_file_in_one_column_has_every_line_on_a_row_of_its_own() {
    let mut change = at_the_greeting();
    go_to(&mut change, GREETING);

    let diff = files(&change).code.file().cloned().expect("a file I am at");

    assert_eq!(diff.head.path.as_str(), GREETING);
    assert_eq!(diff.head.status, FileStatus::Modified);
    assert_eq!((diff.head.added, diff.head.removed), (2, 1));
    assert!(!diff.head.binary);
    let [hunk] = &diff.hunks[..] else {
        panic!("one hunk, and not {:?}", diff.hunks);
    };
    assert_eq!(hunk.old, LineRange { start: 4, count: 3 });
    assert_eq!(hunk.new, LineRange { start: 4, count: 4 });
    assert_eq!(hunk.section, "fn greeting() -> String {");
    assert_eq!(
        hunk.rows,
        [
            unchanged(4, 4, NAME_LINE),
            CodeRow {
                old: Some(cell(5, LineKind::Removed, HELLO_LINE)),
                new: None,
            },
            CodeRow {
                old: None,
                new: Some(cell(5, LineKind::Added, MORNING_LINE)),
            },
            CodeRow {
                old: None,
                new: Some(cell(6, LineKind::Added, FORMAT_LINE)),
            },
            unchanged(6, 7, END_LINE),
        ]
    );
}

#[test]
fn the_diff_of_a_file_in_two_columns_has_a_removed_line_next_to_the_line_that_replaced_it() {
    let mut change = at_the_greeting();
    go_to(&mut change, GREETING);
    command(
        &mut change,
        ChangeCommand::LayOut {
            style: DiffStyle::Split,
        },
    );

    let diff = files(&change).code.file().cloned().expect("a file I am at");

    assert_eq!(
        diff.hunks[0].rows,
        [
            unchanged(4, 4, NAME_LINE),
            CodeRow {
                old: Some(cell(5, LineKind::Removed, HELLO_LINE)),
                new: Some(cell(5, LineKind::Added, MORNING_LINE)),
            },
            CodeRow {
                old: None,
                new: Some(cell(6, LineKind::Added, FORMAT_LINE)),
            },
            unchanged(6, 7, END_LINE),
        ]
    );
}

#[test]
fn every_change_of_the_fixtures_has_files_that_read() {
    for fixture in fixtures::changes() {
        let name = fixture.change.to_string();

        let change = showing_the_fixture(fixture);

        assert!(files(&change).count > 0, "`{name}` changes a file");
    }
}

/// A change of a lockfile and of the manifest it locks.
const LOCKED_PATCH: &str = "\
diff --git a/Cargo.lock b/Cargo.lock
--- a/Cargo.lock
+++ b/Cargo.lock
@@ -1,2 +1,2 @@
 name = \"parsley\"
-version = \"0.90.2\"
+version = \"0.91.0\"
diff --git a/Cargo.toml b/Cargo.toml
--- a/Cargo.toml
+++ b/Cargo.toml
@@ -1 +1 @@
-parsley = \"0.90\"
+parsley = \"0.91\"
";

const LOCKFILE: &str = "Cargo.lock";
const MANIFEST: &str = "Cargo.toml";

/// A window that shows the greeting row, whose change is the one of a lockfile and its manifest.
fn at_the_lockfile() -> ChangeState {
    let mut change = showing(naming_a_change(GREETING_ROW));
    said(&mut change, GREETING_ROW, changed(LOCKED_PATCH));
    change
}

fn diff(change: &ChangeState) -> DiffView {
    files(change).code.file().cloned().expect("a file I am at")
}

#[test]
fn a_lockfile_starts_collapsed_with_its_header_and_its_counts_and_no_lines() {
    let change = at_the_lockfile();

    let diff = diff(&change);

    assert_eq!(diff.head.path.as_str(), LOCKFILE);
    assert!(diff.head.generated);
    assert_eq!(diff.head.fold, Fold::Collapsed);
    assert_eq!((diff.head.added, diff.head.removed), (1, 1));
    assert_eq!(diff.hunks, []);
    assert_eq!(
        (files(&change).added, files(&change).removed),
        (2, 2),
        "a collapsed file counts in what the change gains and loses"
    );
}

#[test]
fn a_file_that_nobody_generated_starts_expanded() {
    let mut change = at_the_lockfile();

    go_to(&mut change, MANIFEST);

    let diff = diff(&change);
    assert_eq!(diff.head.path.as_str(), MANIFEST);
    assert!(!diff.head.generated);
    assert_eq!(diff.head.fold, Fold::Expanded);
    assert_eq!(diff.hunks.len(), 1);
}

#[test]
fn x_shows_the_lines_of_a_collapsed_file_and_hides_them_again() {
    let mut change = at_the_lockfile();
    assert_eq!(
        command_for(COMMANDS, "x", Focus::Commands),
        Some(ChangeCommand::ToggleFold)
    );
    assert_eq!(command_for(COMMANDS, "x", Focus::Text), None);
    let collapsed = diff(&change).key;

    command(&mut change, ChangeCommand::ToggleFold);
    let expanded = diff(&change);
    assert_eq!(expanded.head.fold, Fold::Expanded);
    assert_eq!(expanded.hunks.len(), 1);
    assert_ne!(expanded.key, collapsed, "it is another diff to draw");

    command(&mut change, ChangeCommand::ToggleFold);
    assert_eq!(diff(&change).head.fold, Fold::Collapsed);
    assert_eq!(diff(&change).hunks, []);
}

#[test]
fn any_file_can_be_collapsed() {
    let mut change = at_the_lockfile();
    go_to(&mut change, MANIFEST);

    command(&mut change, ChangeCommand::ToggleFold);

    let diff = diff(&change);
    assert_eq!(diff.head.path.as_str(), MANIFEST);
    assert_eq!(diff.head.fold, Fold::Collapsed);
    assert_eq!(diff.hunks, []);
}

#[test]
fn a_file_stays_as_i_folded_it_while_i_am_elsewhere_and_when_its_change_is_said_again() {
    let mut change = at_the_lockfile();
    said(&mut change, FAREWELL_ROW, changed(FAREWELL_PATCH));
    command(&mut change, ChangeCommand::ToggleFold);

    go_to(&mut change, MANIFEST);
    go_to(&mut change, LOCKFILE);
    assert_eq!(
        diff(&change).head.fold,
        Fold::Expanded,
        "after another file"
    );

    show(&mut change, naming_a_change(FAREWELL_ROW));
    show(&mut change, naming_a_change(GREETING_ROW));
    assert_eq!(diff(&change).head.fold, Fold::Expanded, "after another row");

    said(&mut change, GREETING_ROW, changed(LOCKED_PATCH));
    assert_eq!(
        diff(&change).head.fold,
        Fold::Expanded,
        "after it was said again"
    );

    said(&mut change, FAREWELL_ROW, changed(LOCKED_PATCH));
    show(&mut change, naming_a_change(FAREWELL_ROW));
    assert_eq!(
        diff(&change).head.fold,
        Fold::Collapsed,
        "the lockfile of another row is as its path says"
    );
}

#[test]
fn the_lockfile_of_the_fixtures_starts_collapsed() {
    let lockfiles: Vec<String> = fixtures::changes()
        .into_iter()
        .filter_map(|fixture| {
            let change = showing_the_fixture(fixture);
            let diff = diff(&change);
            (diff.head.fold == Fold::Collapsed).then(|| diff.head.path.to_string())
        })
        .collect();

    assert_eq!(lockfiles, [LOCKFILE]);
}

/// A change that adds one file of `lines` lines.
fn a_new_file_of(lines: usize) -> ChangedFiles {
    let mut patch = format!(
        "diff --git a/src/long.rs b/src/long.rs\nnew file mode 100644\n--- /dev/null\n+++ b/src/long.rs\n@@ -0,0 +1,{lines} @@\n"
    );
    for line in 1..=lines {
        patch.push_str(&format!("+const LINE_{line}: u32 = {line};\n"));
    }
    changed(&patch)
}

#[test]
fn a_diff_is_read_for_its_colours_up_to_a_number_of_lines_and_is_plain_beyond() {
    let mut change = showing(naming_a_change(GREETING_ROW));

    said(
        &mut change,
        GREETING_ROW,
        a_new_file_of(HIGHLIGHTED_UP_TO_LINES),
    );
    assert_eq!(diff(&change).head.syntax, Syntax::Coloured);

    said(
        &mut change,
        GREETING_ROW,
        a_new_file_of(HIGHLIGHTED_UP_TO_LINES + 1),
    );
    let diff = diff(&change);
    assert_eq!(diff.head.syntax, Syntax::Plain);
    assert_eq!(diff.hunks[0].rows.len(), HIGHLIGHTED_UP_TO_LINES + 1);
}

/// Each row of the file tree in sight, as `depth name`, with `v` before an expanded folder and `>` before a
/// collapsed one, and `*` before the row I am at.
fn tree(change: &ChangeState) -> Vec<String> {
    let side = change.side();
    let at = side.at.and_then(|at| side.tree.sight_of(at));
    (0..side.tree.shown.len())
        .filter_map(|sight| {
            let (row, fold) = side.tree.in_sight(sight)?;
            let mark = if at == Some(sight) { "*" } else { "" };
            Some(match row {
                TreeRow::Folder(folder) => {
                    let sign = match fold {
                        Fold::Expanded => "v",
                        Fold::Collapsed => ">",
                    };
                    format!("{mark}{} {sign} {}", folder.depth, folder.name)
                }
                TreeRow::File(file) => format!("{mark}{} {}", file.depth, file.name),
                TreeRow::Unchanged(file) => {
                    format!("{mark}{} {} as it was", file.depth, file.name)
                }
            })
        })
        .collect()
}

fn toggle_folder(change: &mut ChangeState, path: &str) {
    command(
        change,
        ChangeCommand::ToggleFolder {
            path: FolderPath::new(path),
        },
    );
}

fn go_to(change: &mut ChangeState, path: &str) {
    command(
        change,
        ChangeCommand::SelectFile {
            path: FilePath::new(path),
        },
    );
}

#[test]
fn every_folder_starts_expanded() {
    let change = at_the_greeting();

    assert_eq!(
        tree(&change),
        [
            "*0 README.md",
            "0 v src",
            "1 greeting.rs",
            "1 farewell.rs",
            "0 v tests",
            "1 greeting.rs",
        ]
    );
}

#[test]
fn a_collapsed_folder_hides_what_it_holds_and_shows_it_again_when_it_is_expanded() {
    let mut change = at_the_greeting();

    toggle_folder(&mut change, "src");
    assert_eq!(
        tree(&change),
        ["*0 README.md", "0 > src", "0 v tests", "1 greeting.rs"]
    );
    assert_eq!(at(&change), README, "I stay where I am");

    toggle_folder(&mut change, "src");
    assert_eq!(tree(&change).len(), 6);
}

#[test]
fn a_folder_that_the_change_does_not_have_is_not_collapsed() {
    let mut change = at_the_greeting();
    // That I pressed something is all there is to it.
    let before = FilesView {
        i_did_nothing: false,
        ..files(&change)
    };

    toggle_folder(&mut change, "docs");

    assert_eq!(files(&change), before);
}

#[test]
fn the_file_i_am_at_in_a_collapsed_folder_is_at_that_folder() {
    let mut change = at_the_greeting();
    go_to(&mut change, FAREWELL);

    toggle_folder(&mut change, "src");

    assert_eq!(
        tree(&change),
        ["0 README.md", "*0 > src", "0 v tests", "1 greeting.rs"]
    );
    assert_eq!(at(&change), FAREWELL);
}

#[test]
fn coming_to_a_file_expands_the_folders_that_hold_it() {
    let mut change = at_the_greeting();
    toggle_folder(&mut change, "src");
    toggle_folder(&mut change, "tests");

    go_to(&mut change, GREETING);

    assert_eq!(
        tree(&change),
        [
            "0 README.md",
            "0 v src",
            "*1 greeting.rs",
            "1 farewell.rs",
            "0 > tests",
        ]
    );
}

#[test]
fn scrolling_every_file_to_a_file_expands_the_folders_that_hold_it() {
    let mut change = at_the_greeting();
    command(&mut change, ChangeCommand::ToggleScope);
    toggle_folder(&mut change, "tests");

    command(
        &mut change,
        ChangeCommand::InView {
            path: FilePath::new(GREETING_TEST),
        },
    );

    assert_eq!(
        tree(&change).last().map(String::as_str),
        Some("*1 greeting.rs")
    );
}

#[test]
fn shift_x_collapses_the_folder_of_the_file_i_am_at_and_expands_it_again() {
    assert_eq!(
        command_for(COMMANDS, "shift-x", Focus::Commands),
        Some(ChangeCommand::ToggleFolderOfFile)
    );
    assert_eq!(command_for(COMMANDS, "shift-x", Focus::Text), None);
    let mut change = at_the_greeting();
    go_to(&mut change, GREETING);

    command(&mut change, ChangeCommand::ToggleFolderOfFile);
    assert_eq!(
        tree(&change),
        ["0 README.md", "*0 > src", "0 v tests", "1 greeting.rs"]
    );

    command(&mut change, ChangeCommand::ToggleFolderOfFile);
    assert_eq!(tree(&change).len(), 6);
    assert_eq!(at(&change), GREETING);
}

#[test]
fn shift_x_does_nothing_to_a_file_at_the_root() {
    let mut change = at_the_greeting();
    // That I pressed something is all there is to it.
    let before = FilesView {
        i_did_nothing: false,
        ..files(&change)
    };

    command(&mut change, ChangeCommand::ToggleFolderOfFile);

    assert_eq!(files(&change), before);
}

#[test]
fn the_folder_of_the_file_i_am_at_can_be_folded_while_the_tree_is_drawn() {
    let mut change = at_the_greeting();
    let is_offered = |change: &ChangeState| caps(change).contains(&"⇧X".to_owned());
    assert!(!is_offered(&change), "a file at the root is in no folder");

    go_to(&mut change, GREETING);
    assert!(is_offered(&change));
    command(&mut change, ChangeCommand::ToggleFolderOfFile);
    assert!(is_offered(&change), "it is collapsed, and can be expanded");
    command(&mut change, ChangeCommand::ToggleFileTree);
    assert!(!is_offered(&change));
}

#[test]
fn folders_stay_collapsed_in_their_row_while_i_look_at_another() {
    let mut change = at_the_greeting();
    toggle_folder(&mut change, "src");

    show(&mut change, naming_a_change(FAREWELL_ROW));
    assert_eq!(tree(&change), ["0 v src", "*1 farewell.rs"], "another row");

    show(&mut change, naming_a_change(GREETING_ROW));
    assert_eq!(
        tree(&change),
        ["*0 README.md", "0 > src", "0 v tests", "1 greeting.rs"]
    );
}

#[test]
fn the_tree_of_the_large_change_nests_its_folders_and_joins_a_folder_that_holds_one_folder_alone() {
    let mut change = showing(naming_a_change(GREETING_ROW));
    heard(
        &mut change,
        GREETING_ROW,
        fixtures::large(fixtures::LARGE_FILES, 1),
    );

    let drawn = tree(&change);
    assert_eq!(
        drawn[..3],
        ["0 v crates", "1 v part_0/src", "*2 module_0.rs"]
    );
    let part_2 = drawn
        .iter()
        .position(|row| row == "1 v part_2")
        .expect("part_2 holds its lockfile beside src");
    assert_eq!(drawn[part_2 + 1], "2 v src");
    assert!(drawn.contains(&"2 Cargo.lock".to_owned()));

    toggle_folder(&mut change, "crates");
    assert_eq!(tree(&change), ["*0 > crates"]);
}

const WORKSPACE: &str = "workspace:widgets/farewell";

/// A change of the branch `fix/links` in `repository`.
fn change_in(repository: &str) -> ChangeRef {
    ChangeRef {
        repository: format!("example.com/acme/{repository}").parse().unwrap(),
        branch: "fix/links".to_owned(),
    }
}

/// A workspace of three repositories, at `repository`: the second one has no pull request.
fn at_repository(repository: &str) -> Subject {
    Subject::Changes {
        row: RowId::new(WORKSPACE),
        changes: ["gizmos", "gadgets", "widgets"].map(change_in).to_vec(),
        at: Some(change_in(repository)),
    }
}

/// A change of the diff `patch` whose pushed head is at `head`, which I did not read.
fn unread_at(head: &str, patch: &str) -> ChangeContent {
    ChangeContent {
        files: ready(patch),
        heads: Heads {
            local: None,
            pushed: Some(HeadAt {
                commit: head.to_owned(),
                at: "2026-01-01T09:00:00Z".parse().unwrap(),
            }),
        },
        state: Some(ReadState::Unread { new: None }),
        ..ChangeContent::default()
    }
}

fn said_in(change: &mut ChangeState, repository: &str, content: ChangeContent) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Content {
        change: change_in(repository),
        message: Box::new(StreamMessage::Snapshot(Snapshot {
            run: run(),
            revision: Revision::new(1),
            state: content,
        })),
    })
}

/// A window at `repository` of the workspace, with everything of its changes said.
fn showing_the_workspace(options: ChangeOptions, repository: &str) -> ChangeState {
    let mut change = ChangeState::with_options(options);
    for (repository, files) in [
        ("gizmos", ready(GREETING_PATCH)),
        ("gadgets", ChangeFiles::NoPullRequest),
        ("widgets", ready(FAREWELL_PATCH)),
    ] {
        let content = ChangeContent {
            files,
            ..ChangeContent::default()
        };
        said_in(&mut change, repository, content);
    }
    show(&mut change, at_repository(repository));
    change
}

fn every_file() -> ChangeOptions {
    ChangeOptions {
        scope: DiffScope::AllFiles,
        ..ChangeOptions::default()
    }
}

#[test]
fn a_workspace_of_several_repositories_has_each_as_a_folder_with_the_paths_of_its_files_below_it() {
    let change = showing_the_workspace(ChangeOptions::default(), "widgets");

    let files = files(&change);

    assert_eq!(files.count, 5);
    let folders: Vec<&str> = tree_folders_at_the_root(&files);
    assert_eq!(folders, ["gizmos", "gadgets", "widgets"]);
    let code = files.code.file().expect("a file I am at");
    assert_eq!(code.head.path.as_str(), "widgets/src/farewell.rs");
    assert_eq!(code.head.path_in_repository.as_str(), FAREWELL);
    let head = change.head().expect("a change I am at");
    assert_eq!(head.change, change_in("widgets"));
    assert_eq!(head.repository.as_deref(), Some("widgets"));
}

fn tree_folders_at_the_root(files: &FilesView) -> Vec<&str> {
    let rows = files.tree.rows.iter();
    rows.filter_map(|row| match row {
        TreeRow::Folder(folder) if folder.depth == 0 => Some(folder.name.as_str()),
        TreeRow::Folder(_) | TreeRow::File(_) | TreeRow::Unchanged(_) => None,
    })
    .collect()
}

#[test]
fn every_file_of_a_workspace_has_a_head_before_each_repository_and_says_which_has_no_files() {
    let change = showing_the_workspace(every_file(), "gizmos");
    let files = files(&change);
    let whole = files.code.all_files().expect("every file");
    let rows: Vec<AllFilesRow> = (0..whole.rows()).filter_map(|row| whole.row(row)).collect();

    let between: Vec<AllFilesRow> = rows
        .iter()
        .copied()
        .filter(|row| row.file().is_none())
        .collect();
    assert_eq!(
        between,
        [
            AllFilesRow::Change { change: 0 },
            AllFilesRow::Gap,
            AllFilesRow::Change { change: 1 },
            AllFilesRow::NoFiles { change: 1 },
            AllFilesRow::Gap,
            AllFilesRow::Change { change: 2 },
        ]
    );
    let no_files: Vec<Option<NoFiles>> = files.parts.iter().map(|part| part.no_files).collect();
    let no_pull_request = NoFiles::Missing(Missing::NoPullRequest);
    assert_eq!(no_files, [None, Some(no_pull_request), None]);
}

#[test]
fn going_to_a_repository_puts_what_it_changes_at_the_top_below_its_head() {
    let mut change = showing_the_workspace(every_file(), "gizmos");

    for (repository, place, expected) in [("gadgets", 1, None), ("widgets", 2, Some(4))] {
        show(&mut change, at_repository(repository));

        let files = files(&change);
        let whole = files.code.all_files().expect("every file");
        let row = whole.jump().row;
        assert_eq!(whole.at(), expected);
        assert_eq!(
            whole.row(row - 1),
            Some(AllFilesRow::Change { change: place }),
            "the head of {repository} is above it"
        );
        assert_eq!(change.on(), Some(&change_in(repository)));
    }
}

#[test]
fn scrolling_into_another_repository_says_so_once_and_reads_its_change() {
    let mut change = ChangeState::with_options(every_file());
    show(&mut change, at_repository("gizmos"));
    for (repository, patch) in [("gizmos", GREETING_PATCH), ("widgets", FAREWELL_PATCH)] {
        let content = unread_at(HEAD, patch);
        let read = |event: &ChangeEvent| matches!(event, ChangeEvent::Read { .. });
        let events = said_in(&mut change, repository, content);
        assert_eq!(
            events.iter().any(read),
            repository == "gizmos",
            "only the one I am at is read: {events:?}"
        );
    }
    let path = FilePath::new("widgets/src/farewell.rs");
    let scrolled = ChangeCommand::InView { path };

    let events = command(&mut change, scrolled.clone());
    let again = command(&mut change, scrolled);

    let widgets = change_in("widgets");
    assert!(events.contains(&ChangeEvent::CameTo {
        change: widgets.clone()
    }));
    assert!(events.contains(&ChangeEvent::Read {
        change: widgets,
        head: HEAD.to_owned()
    }));
    assert_eq!(again, []);
}

fn whole(change: &ChangeState) -> AllFiles {
    files(change).code.all_files().cloned().expect("every file")
}

/// The files of the change in `repository` are those of `patch` now, or on their way.
fn files_changed(
    change: &mut ChangeState,
    repository: &str,
    files: ChangeFiles,
) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Content {
        change: change_in(repository),
        message: Box::new(changed_at(2, ContentChange::FilesChanged(files))),
    })
}

/// The row of every file that is the line `at` of the file at `path`.
fn row_of_line(whole: &AllFiles, path: &str, at: usize) -> usize {
    let is_it = |file: &usize| whole.head(*file).is_some_and(|it| it.path.as_str() == path);
    let file = (0..whole.count()).find(is_it).expect("a file at the path");
    whole.first_row(file).expect("its head") + HEAD_ROWS + at
}

/// The path of the file of `row`, and which part of it that is.
fn what_is_at(whole: &AllFiles, row: usize) -> (String, Part) {
    let Some(AllFilesRow::File { file, part }) = whole.row(row) else {
        panic!("a row of a file, and not {:?}", whole.row(row));
    };
    (whole.head(file).expect("its head").path.to_string(), part)
}

/// Selects the code from the start of `from` to the end of `to`, both rows of the code.
fn select_rows(change: &mut ChangeState, from: usize, to: usize) {
    let point = |row, column| CodePoint {
        row,
        side: Side::Unified,
        column,
    };
    let press = ChangeCommand::Press {
        at: point(from, 0),
        press: Press::Place,
    };
    command(change, press);
    let to = point(to, usize::MAX);
    command(change, ChangeCommand::Drag { to });
    command(change, ChangeCommand::Release);
}

fn copied(change: &mut ChangeState) -> Option<String> {
    let events = command(change, ChangeCommand::Copy);
    events.into_iter().find_map(|event| match event {
        ChangeEvent::Copied { text } => Some(text),
        _ => None,
    })
}

const GOODBYE: &str = "widgets/src/farewell.rs";

#[test]
fn the_code_and_the_selection_stay_when_the_files_of_another_repository_arrive() {
    let mut change = showing_the_workspace(every_file(), "widgets");
    let before = whole(&change);
    let goodbye = row_of_line(&before, GOODBYE, 2);
    select_rows(&mut change, goodbye, goodbye);
    assert_eq!(copied(&mut change).as_deref(), Some("fn goodbye() {}"));

    files_changed(&mut change, "gadgets", ready(LOCKED_PATCH));
    files_changed(&mut change, "gizmos", ready(FAREWELL_PATCH));

    let after = whole(&change);
    assert_ne!(after.rows(), before.rows());
    assert_eq!(copied(&mut change).as_deref(), Some("fn goodbye() {}"));
    let now = after.row_from(&before, goodbye, Side::Unified);
    assert_eq!(what_is_at(&after, now), (GOODBYE.to_owned(), Part::Line(2)));
    let jump = after.jump();
    assert_eq!(
        what_is_at(&after, jump.row),
        (GOODBYE.to_owned(), Part::Head)
    );
    assert_eq!(
        files(&change)
            .code
            .head()
            .map(|it| it.path.to_string())
            .as_deref(),
        Some(GOODBYE)
    );
    assert_eq!(change.on(), Some(&change_in("widgets")));
}

#[test]
fn a_file_that_changed_itself_keeps_its_nearest_line_and_one_that_is_gone_goes_to_the_next() {
    const GREETING_IN_GIZMOS: &str = "gizmos/src/greeting.rs";
    let longer = GREETING_PATCH.replace(
        "@@ -4,3 +4,4 @@ fn greeting() -> String {\n",
        "@@ -4,3 +4,6 @@ fn greeting() -> String {\n+    // One.\n+    // Two.\n",
    );
    let mut change = showing_the_workspace(every_file(), "gizmos");
    let before = whole(&change);
    let format = row_of_line(&before, GREETING_IN_GIZMOS, 4);
    select_rows(&mut change, format, format);
    assert_eq!(copied(&mut change).as_deref(), Some(FORMAT_LINE));

    files_changed(&mut change, "gizmos", ready(&longer));
    let after = whole(&change);
    let now = after.row_from(&before, format, Side::Unified);
    let line_6 = (GREETING_IN_GIZMOS.to_owned(), Part::Line(6));
    assert_eq!(what_is_at(&after, now), line_6);
    assert_eq!(copied(&mut change).as_deref(), Some(FORMAT_LINE));

    let without = change.handle(ChangeInput::Content {
        change: change_in("gizmos"),
        message: Box::new(changed_at(
            3,
            ContentChange::FilesChanged(ready(FAREWELL_PATCH)),
        )),
    });
    let gone = whole(&change);
    let now = gone.row_from(&after, now, Side::Unified);
    let next = ("gizmos/src/farewell.rs".to_owned(), Part::Head);
    assert_eq!(what_is_at(&gone, now), next);
    assert_eq!(copied(&mut change), None);
    assert!(
        !without
            .iter()
            .any(|it| matches!(it, ChangeEvent::CameTo { .. }))
    );
}

#[test]
fn the_files_stay_while_the_ones_of_the_next_head_are_on_their_way() {
    let mut change = showing_the_workspace(every_file(), "gizmos");
    let before = files(&change);

    let head = "2".repeat(40);
    files_changed(&mut change, "gizmos", ChangeFiles::Fetching { head });

    assert_eq!(files(&change), before);
}

#[test]
fn the_last_one_counts_at_the_end_of_the_code_and_a_repository_without_files_can_be_come_to() {
    let mut change = showing_the_workspace(every_file(), "gizmos");
    let code = whole(&change);
    let end = code.rows();
    let gadgets = (0..end)
        .find(|row| code.row(*row) == Some(AllFilesRow::NoFiles { change: 1 }))
        .expect("a row that says why");

    assert_eq!(
        code.in_view(0..end),
        Some(Place::File(0)),
        "all is in sight"
    );
    assert_eq!(code.in_view(2..end - 1), Some(Place::File(0)));
    assert_eq!(code.in_view(2..end), Some(Place::File(4)));
    let at_gadgets = code.in_view(gadgets..end - 1);
    assert_eq!(at_gadgets, Some(Place::NoFiles(1)));

    let gadgets = change_in("gadgets");
    let in_view = ChangeCommand::ChangeInView {
        change: gadgets.clone(),
    };
    let events = command(&mut change, in_view);

    let came = ChangeEvent::CameTo {
        change: gadgets.clone(),
    };
    assert_eq!(events, [came]);
    assert_eq!(change.head().map(|head| head.change), Some(gadgets));
    assert_eq!(whole(&change).place(), Some(Place::NoFiles(1)));
    assert_eq!(whole(&change).jump(), code.jump(), "the code stays");
    assert_eq!(files(&change).at, None);
}

const HEAD: &str = "1111111111111111111111111111111111111111";

/// The changes that `events` say I read.
fn read_in(events: &[ChangeEvent]) -> Vec<ChangeRef> {
    let read = events.iter().filter_map(|event| match event {
        ChangeEvent::Read { change, .. } => Some(change.clone()),
        _ => None,
    });
    read.collect()
}

/// A window at `gizmos` of the workspace, which I selected, with `gizmos` and `widgets` said to be unread.
fn with_two_unread() -> ChangeState {
    let mut change = ChangeState::with_options(every_file());
    show(&mut change, at_repository("gizmos"));
    let events = said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    assert_eq!(read_in(&events), [change_in("gizmos")]);
    said_in(&mut change, "widgets", unread_at(HEAD, FAREWELL_PATCH));
    change
}

#[test]
fn a_repository_that_is_whole_in_sight_is_read_once_in_a_workspace_that_i_selected() {
    let mut change = with_two_unread();
    let code = whole(&change);
    assert_eq!(
        code.whole_in(0..code.rows()),
        [0, 2],
        "the one between has no files"
    );
    assert_eq!(code.whole_in(2..code.rows()), [2]);
    let in_sight = ChangeCommand::WholeInSight {
        changes: vec![change_in("gizmos"), change_in("widgets")],
    };

    let events = command(&mut change, in_sight.clone());
    assert_eq!(read_in(&events), [change_in("widgets")]);
    assert_eq!(events.len(), 1, "I am still where I was: {events:?}");
    assert_eq!(command(&mut change, in_sight), []);
}

#[test]
fn what_was_in_sight_while_i_only_passed_a_workspace_is_read_once_i_chose_it() {
    let mut change = ChangeState::with_options(every_file());
    change.handle(ChangeInput::Show {
        subject: at_repository("gizmos"),
        by: SelectedBy::Itself,
    });
    let passes = said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    said_in(&mut change, "widgets", unread_at(HEAD, FAREWELL_PATCH));
    let changes = vec![change_in("gizmos"), change_in("widgets")];
    let in_sight = command(&mut change, ChangeCommand::WholeInSight { changes });
    assert_eq!(read_in(&passes), []);
    assert_eq!(read_in(&in_sight), []);

    let chosen = show(&mut change, at_repository("gizmos"));

    assert_eq!(
        read_in(&chosen),
        [change_in("gizmos"), change_in("widgets")]
    );
}

/// The workspace of `changes`, at `at`.
fn workspace_of(changes: &[&str], at: Option<&str>) -> Subject {
    Subject::Changes {
        row: RowId::new(WORKSPACE),
        changes: changes.iter().map(|it| change_in(it)).collect(),
        at: at.map(change_in),
    }
}

#[test]
fn a_repository_that_joins_or_leaves_leaves_what_i_chose_chosen() {
    let mut change = with_two_unread();
    let by_itself = |subject| ChangeInput::Show {
        subject,
        by: SelectedBy::Itself,
    };

    let joined = workspace_of(&["gears", "gizmos", "gadgets", "widgets"], Some("gizmos"));
    assert_eq!(show(&mut change, joined), []);
    // The one I was at leaves, and the selection goes to another by itself.
    let left = workspace_of(&["gears", "gadgets", "widgets"], Some("gears"));
    let events = change.handle(by_itself(left));
    assert_eq!(read_in(&events), []);

    let path = FilePath::new(GOODBYE);
    let events = command(&mut change, ChangeCommand::SelectFile { path });
    assert_eq!(read_in(&events), [change_in("widgets")]);
}

#[test]
fn a_change_that_i_opened_is_still_read_when_another_repository_joins_before_its_stream_says_it() {
    let mut change = ChangeState::new();
    show(&mut change, workspace_of(&["gizmos"], Some("gizmos")));
    show(
        &mut change,
        workspace_of(&["gizmos", "widgets"], Some("gizmos")),
    );

    let events = said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));

    assert_eq!(read_in(&events), [change_in("gizmos")]);
}

#[test]
fn my_place_and_my_folds_stay_when_a_second_repository_joins_and_leaves_again() {
    let mut change = ChangeState::new();
    said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    said_in(&mut change, "widgets", unread_at(HEAD, FAREWELL_PATCH));
    show(&mut change, workspace_of(&["gizmos"], Some("gizmos")));
    go_to(&mut change, GREETING);
    command(&mut change, ChangeCommand::ToggleFold);
    toggle_folder(&mut change, "tests");

    show(
        &mut change,
        workspace_of(&["gizmos", "widgets"], Some("gizmos")),
    );

    let code = files(&change).code.head().expect("the file I am at");
    assert_eq!(code.path.as_str(), "gizmos/src/greeting.rs");
    assert_eq!(code.fold, Fold::Collapsed);
    assert_eq!(
        tree(&change),
        [
            "0 v gizmos",
            "1 README.md",
            "1 v src",
            "*2 greeting.rs",
            "2 farewell.rs",
            "1 > tests",
            "0 v widgets",
            "1 v src",
            "2 farewell.rs",
        ]
    );

    toggle_folder(&mut change, "widgets");
    show(&mut change, workspace_of(&["gizmos"], Some("gizmos")));

    assert_eq!(at(&change), GREETING);
    assert_eq!(
        tree(&change),
        [
            "0 README.md",
            "0 v src",
            "*1 greeting.rs",
            "1 farewell.rs",
            "0 > tests"
        ]
    );
}

#[test]
fn a_repository_that_names_no_branch_leaves_the_others_shown_and_reads_none() {
    let mut change = ChangeState::with_options(every_file());

    let mut events = show(&mut change, workspace_of(&["gizmos", "widgets"], None));
    let gizmos = unread_at(HEAD, GREETING_PATCH);
    events.extend(said_in(&mut change, "gizmos", gizmos));
    let widgets = unread_at(HEAD, FAREWELL_PATCH);
    events.extend(said_in(&mut change, "widgets", widgets));

    assert_eq!(files(&change).count, 5);
    let is_said = |event: &ChangeEvent| matches!(event, ChangeEvent::FileOpened { .. });
    assert!(events.iter().all(is_said), "I went nowhere: {events:?}");

    let path = FilePath::new(GOODBYE);
    let events = command(&mut change, ChangeCommand::SelectFile { path });
    assert_eq!(read_in(&events), [change_in("widgets")]);
}

#[test]
fn the_head_has_the_code_of_the_repository_and_says_whose_it_is_and_where_it_goes_when_that_is_not_usual()
 {
    let about = |concern, base: &str| {
        About::from(&ChangeSummary {
            base: Some(base.to_owned()),
            pull_request: Some(PullRequest {
                number: 12,
                code: None,
                title: "Links".to_owned(),
                author: "robin".to_owned(),
                draft: false,
                head_commit: HEAD.to_owned(),
                checks: Some(Checks::default()),
                updated_at: "2026-01-01T09:00:00Z".parse().unwrap(),
                url: "https://example.com/acme/widgets/pull/12".to_owned(),
                concern: Some(concern),
            }),
            ..ChangeSummary::default()
        })
    };
    let said = |about| match about {
        About::PullRequest { author, base, .. } => (author, base),
        other => panic!("a pull request, and not {other:?}"),
    };
    assert_eq!(said(about(Concern::OpenedByMe, "main")), (None, None));
    assert_eq!(
        said(about(Concern::AsksMyReview, "release/2")),
        (Some("robin".to_owned()), Some("release/2".to_owned()))
    );

    let mut change = showing_the_workspace(every_file(), "widgets");
    let codes = [(change_in("widgets").repository, "w".parse().unwrap())];
    change.handle(ChangeInput::Coded(codes.into()));
    let code = change.head().and_then(|head| head.code);
    assert_eq!(code.map(|it| it.to_string()).as_deref(), Some("w"));
}

/// The workspace opens on the overview of `gizmos`, and the code under it has both repositories whole in sight.
fn with_two_under_the_overview() -> ChangeState {
    let mut change = with_two_unread();
    assert_eq!(command(&mut change, ChangeCommand::ToggleOverview).len(), 1);
    let covered = command(&mut change, whole_in_sight(&["gizmos", "widgets"]));
    assert_eq!(read_in(&covered), [], "I do not see it");
    change
}

#[test]
fn a_repository_under_the_overview_is_read_once_the_overview_closes() {
    for closes in [
        ChangeCommand::ToggleOverview,
        ChangeCommand::LeaveTheOverview,
    ] {
        let mut change = with_two_under_the_overview();
        window_is(&mut change, Attention::Behind);
        let back = window_is(&mut change, Attention::InFront);
        assert_eq!(read_in(&back), [], "it is still covered");

        let events = command(&mut change, closes);
        assert_eq!(read_in(&events), [change_in("widgets")]);
    }
}

#[test]
fn a_repository_that_the_covered_code_comes_to_is_read_once_the_overview_closes() {
    let mut change = with_two_unread();
    command(&mut change, ChangeCommand::ToggleOverview);
    let path = FilePath::new(GOODBYE);
    let events = command(&mut change, ChangeCommand::InView { path });
    assert_eq!(read_in(&events), []);
    let events = command(&mut change, ChangeCommand::ToggleOverview);
    assert_eq!(read_in(&events), [change_in("widgets")]);
}

fn window_is(change: &mut ChangeState, attention: Attention) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Window(attention))
}

/// The tab of Changes of the workspace of [`workspace_of`] is in front, or behind another one.
fn tab_is(change: &mut ChangeState, tab: Attention, by: SelectedBy) -> Vec<ChangeEvent> {
    let subject = workspace_of(&["gizmos"], None);
    let row = subject.row().cloned().expect("a row");
    change.handle(ChangeInput::Tab { row, tab, by })
}

#[test]
fn a_change_behind_another_tab_is_read_when_i_go_to_its_tab() {
    let mut change = ChangeState::new();
    tab_is(&mut change, Attention::Behind, SelectedBy::Itself);

    show(&mut change, workspace_of(&["gizmos"], Some("gizmos")));
    let said = said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    assert_eq!(read_in(&said), [], "a session is in front");
    assert_eq!(change.command_for("x", Focus::Commands), None);
    let hide = change.command_for("alt-f", Focus::Commands);
    assert_eq!(hide, Some(ChangeCommand::ToggleFileTree));

    let went = tab_is(&mut change, Attention::InFront, SelectedBy::Me);
    assert_eq!(read_in(&went), [change_in("gizmos")]);
}

#[test]
fn a_tab_that_comes_in_front_by_itself_reads_nothing_until_i_go_there() {
    let mut change = ChangeState::new();
    tab_is(&mut change, Attention::Behind, SelectedBy::Itself);
    show(&mut change, workspace_of(&["gizmos"], Some("gizmos")));
    said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));

    // The tabs are those of another row before the change hears that this one is selected.
    let tabs_of_another = change.handle(ChangeInput::Tab {
        row: RowId::new("another"),
        tab: Attention::InFront,
        by: SelectedBy::Itself,
    });
    assert_eq!(read_in(&tabs_of_another), []);

    tab_is(&mut change, Attention::Behind, SelectedBy::Itself);
    let revealed = tab_is(&mut change, Attention::InFront, SelectedBy::Itself);
    assert_eq!(read_in(&revealed), []);
    let in_sight = command(&mut change, whole_in_sight(&["gizmos"]));
    assert_eq!(read_in(&in_sight), []);

    let went = tab_is(&mut change, Attention::InFront, SelectedBy::Me);
    assert_eq!(read_in(&went), [change_in("gizmos")]);
}

fn whole_in_sight(changes: &[&str]) -> ChangeCommand {
    ChangeCommand::WholeInSight {
        changes: changes.iter().map(|it| change_in(it)).collect(),
    }
}

#[test]
fn what_the_overview_covered_is_not_read_when_i_choose_a_file_somewhere_else() {
    let mut change = ChangeState::with_options(every_file());
    let three = workspace_of(&["gears", "gizmos", "widgets"], Some("gears"));
    show(&mut change, three);
    let events = said_in(&mut change, "gears", unread_at(HEAD, LOCKED_PATCH));
    assert_eq!(read_in(&events), [change_in("gears")]);
    said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    said_in(&mut change, "widgets", unread_at(HEAD, FAREWELL_PATCH));
    command(&mut change, ChangeCommand::ToggleOverview);
    let covered = command(&mut change, whole_in_sight(&["gears", "gizmos"]));
    assert_eq!(read_in(&covered), []);

    let path = FilePath::new(GOODBYE);
    let events = command(&mut change, ChangeCommand::SelectFile { path });
    assert_eq!(read_in(&events), [change_in("widgets")]);
    let there = command(&mut change, whole_in_sight(&["gizmos", "widgets"]));
    assert_eq!(read_in(&there), [change_in("gizmos")]);
}

/// `gizmos` alone, which I selected and read, and then the window goes behind another one and `widgets` joins.
fn with_one_that_joined_behind() -> ChangeState {
    let mut change = ChangeState::with_options(every_file());
    show(&mut change, workspace_of(&["gizmos"], Some("gizmos")));
    let events = said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    assert_eq!(read_in(&events), [change_in("gizmos")]);
    window_is(&mut change, Attention::Behind);
    let both = workspace_of(&["gizmos", "widgets"], Some("gizmos"));
    show(&mut change, both);
    let events = said_in(&mut change, "widgets", unread_at(HEAD, FAREWELL_PATCH));
    assert_eq!(read_in(&events), []);
    change
}

#[test]
fn a_repository_that_comes_in_sight_behind_another_window_is_read_once_i_am_back() {
    let mut change = with_one_that_joined_behind();
    let both = whole_in_sight(&["gizmos", "widgets"]);
    assert_eq!(command(&mut change, both), []);

    let events = window_is(&mut change, Attention::InFront);
    assert_eq!(
        events,
        [ChangeEvent::Read {
            change: change_in("widgets"),
            head: HEAD.to_owned()
        }]
    );
    window_is(&mut change, Attention::Behind);
    assert_eq!(window_is(&mut change, Attention::InFront), []);
}

#[test]
fn a_repository_that_is_out_of_sight_again_when_i_am_back_stays_unread() {
    let mut change = with_one_that_joined_behind();
    command(&mut change, whole_in_sight(&["gizmos", "widgets"]));
    command(&mut change, whole_in_sight(&["gizmos"]));
    assert_eq!(window_is(&mut change, Attention::InFront), []);

    // The code is laid out anew, and did not say yet what is in sight.
    let mut change = with_one_that_joined_behind();
    command(&mut change, whole_in_sight(&["gizmos", "widgets"]));
    files_changed(&mut change, "gizmos", ready(LOCKED_PATCH));
    assert_eq!(read_in(&window_is(&mut change, Attention::InFront)), []);
    let events = command(&mut change, whole_in_sight(&["widgets"]));
    assert_eq!(read_in(&events), [change_in("widgets")]);
}

#[test]
fn a_file_that_i_scroll_to_behind_another_window_reads_its_change_when_i_am_back_at_it() {
    let to = |path: &str| ChangeCommand::InView {
        path: FilePath::new(path),
    };
    let mut change = with_one_that_joined_behind();
    assert_eq!(read_in(&command(&mut change, to(GOODBYE))), []);
    let events = window_is(&mut change, Attention::InFront);
    assert_eq!(read_in(&events), [change_in("widgets")]);

    let mut change = with_one_that_joined_behind();
    command(&mut change, to(GOODBYE));
    command(&mut change, to("gizmos/src/greeting.rs"));
    let events = window_is(&mut change, Attention::InFront);
    assert_eq!(read_in(&events), [change_in("gizmos")], "I am back at it");
}

#[test]
fn a_change_that_i_opened_is_read_when_i_am_back_if_its_stream_spoke_behind_another_window() {
    let mut change = ChangeState::new();
    show(&mut change, workspace_of(&["gizmos"], Some("gizmos")));
    window_is(&mut change, Attention::Behind);

    let said = said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));

    assert_eq!(read_in(&said), []);
    let events = window_is(&mut change, Attention::InFront);
    assert_eq!(read_in(&events), [change_in("gizmos")]);
}

#[test]
fn a_change_that_i_come_back_to_is_read_at_the_head_it_has_now_and_not_at_the_one_it_had() {
    let widgets = change_in("widgets");
    let read_at = |head: &str| ChangeEvent::Read {
        change: widgets.clone(),
        head: head.to_owned(),
    };
    let (before, now) = ("1".repeat(40), "2".repeat(40));
    let row = Subject::one(RowId::new(WORKSPACE), widgets.clone());
    let mut change = ChangeState::new();
    // I passed it, and read nothing of it.
    change.handle(ChangeInput::Show {
        subject: row.clone(),
        by: SelectedBy::Itself,
    });
    let passed = said_in(&mut change, "widgets", unread_at(&before, FAREWELL_PATCH));
    assert!(!passed.contains(&read_at(&before)));
    show(&mut change, naming_a_change(GREETING_ROW));

    let back = show(&mut change, row);
    assert!(!back.contains(&read_at(&before)), "{back:?}");
    let said = said_in(&mut change, "widgets", unread_at(&now, FAREWELL_PATCH));
    assert!(said.contains(&read_at(&now)), "{said:?}");
}

#[test]
fn a_change_that_the_row_i_left_names_too_is_read_at_once() {
    let widgets = change_in("widgets");
    let head = "1".repeat(40);
    let mut change = ChangeState::new();
    change.handle(ChangeInput::Show {
        subject: Subject::one(RowId::new(WORKSPACE), widgets.clone()),
        by: SelectedBy::Itself,
    });
    said_in(&mut change, "widgets", unread_at(&head, FAREWELL_PATCH));

    // Its stream goes on, so nothing says it again.
    let another = Subject::one(RowId::new("workspace:widgets/again"), widgets.clone());
    let shown = show(&mut change, another);

    let read = ChangeEvent::Read {
        change: widgets,
        head,
    };
    assert!(shown.contains(&read), "{shown:?}");
}

#[test]
fn a_change_that_i_had_read_is_read_again_when_i_come_back_to_new_commits_of_it() {
    let widgets = change_in("widgets");
    let (before, now) = ("1".repeat(40), "2".repeat(40));
    let row = Subject::one(RowId::new(WORKSPACE), widgets.clone());
    let mut change = showing(row.clone());
    let was_read = ChangeContent {
        state: Some(ReadState::Read),
        ..unread_at(&before, FAREWELL_PATCH)
    };
    said_in(&mut change, "widgets", was_read);
    show(&mut change, naming_a_change(GREETING_ROW));

    show(&mut change, row);
    let said = said_in(&mut change, "widgets", unread_at(&now, FAREWELL_PATCH));

    let read = ChangeEvent::Read {
        change: widgets,
        head: now,
    };
    assert!(said.contains(&read), "{said:?}");
}

#[test]
fn what_is_held_of_a_change_that_left_the_inbox_goes_once_no_row_shows_it() {
    let is_drawn =
        |change: &ChangeState| matches!(change.view(), ChangeView::Files(files) if files.count > 0);
    let mut change = ChangeState::new();
    show(&mut change, workspace_of(&["gizmos"], None));
    said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    change.handle(ChangeInput::Gone(vec![change_in("gizmos")]));
    assert!(is_drawn(&change), "I am looking at it");

    show(&mut change, workspace_of(&["widgets"], None));
    said_in(&mut change, "widgets", unread_at(HEAD, GREETING_PATCH));
    show(&mut change, workspace_of(&["gizmos"], None));
    assert!(!is_drawn(&change), "it is said again if it is there");

    show(&mut change, workspace_of(&["widgets"], None));
    assert!(is_drawn(&change), "this one did not leave");
}

#[test]
fn a_repository_that_i_left_before_its_stream_spoke_stays_unread_until_i_am_there_again() {
    let mut change = ChangeState::with_options(every_file());
    let both = |at| workspace_of(&["gizmos", "widgets"], Some(at));
    show(&mut change, both("gizmos"));
    show(&mut change, both("widgets"));

    let left = said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    assert_eq!(read_in(&left), []);
    let here = said_in(&mut change, "widgets", unread_at(HEAD, FAREWELL_PATCH));
    assert_eq!(read_in(&here), [change_in("widgets")]);

    let back = show(&mut change, both("gizmos"));
    assert_eq!(read_in(&back), [change_in("gizmos")]);
}

#[test]
fn a_repository_that_i_left_is_read_once_the_whole_of_it_is_in_sight() {
    let mut change = ChangeState::with_options(every_file());
    let both = |at| workspace_of(&["gizmos", "widgets"], Some(at));
    show(&mut change, both("gizmos"));
    show(&mut change, both("widgets"));
    said_in(&mut change, "gizmos", unread_at(HEAD, GREETING_PATCH));
    said_in(&mut change, "widgets", unread_at(HEAD, FAREWELL_PATCH));

    let in_sight = command(&mut change, whole_in_sight(&["gizmos", "widgets"]));
    assert_eq!(read_in(&in_sight), [change_in("gizmos")]);
}

#[test]
fn a_change_that_grew_too_large_says_so_and_no_longer_shows_the_diff_of_the_head_before() {
    let mut change = showing(naming_a_change(GREETING_ROW));
    heard(&mut change, GREETING_ROW, snapshot(ready(GREETING_PATCH)));
    let head = || "2".repeat(40);
    let fetching = ContentChange::FilesChanged(ChangeFiles::Fetching { head: head() });
    heard(&mut change, GREETING_ROW, changed_at(2, fetching));
    assert_eq!(files(&change).count, 4);

    let too_large = ContentChange::FilesChanged(ChangeFiles::TooLarge { head: head() });
    heard(&mut change, GREETING_ROW, changed_at(3, too_large));
    assert_eq!(*change.view(), ChangeView::TooLarge);
    assert!(change.head().is_some(), "what else is known of it stays");
}
