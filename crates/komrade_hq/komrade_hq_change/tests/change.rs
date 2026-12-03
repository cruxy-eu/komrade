//! The files of the shown row and the diff of the file I am at, driven as the app drives the state.

use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeState, ChangeView, ChangedFiles, CodeCell,
    CodeRow, DiffStyle, DiffView, FileStatus, FileView, FilesView, Fold, HIGHLIGHTED_UP_TO_LINES,
    KEYMAP, Layout, LineKind, LineRange, SPLIT_FROM_COLUMNS, Subject, Syntax, TreeRow, UnseenLines,
    fixtures,
};
use std::sync::Arc;

use komrade_hq_shell::{FilePath, Focus, Hint, HintKind, PullRequestRef, RowId, command_for};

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

/// The number of the one pull request these tests speak of. The state shows a row, and that it has a pull request
/// is what says that the row names a change.
const NUMBER: u64 = 7;

/// A row with a pull request, as the rest of the app names it.
fn pull_request(row: &str) -> Subject {
    Subject::PullRequest {
        row: RowId::new(row),
        pull_request: PullRequestRef {
            repository: "example.com/acme/widgets".parse().unwrap(),
            number: NUMBER,
        },
    }
}

/// A window that shows `subject`, and was told nothing of any row.
fn showing(subject: Subject) -> ChangeState {
    let mut change = ChangeState::new();
    show(&mut change, subject);
    change
}

fn show(change: &mut ChangeState, subject: Subject) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Show(subject))
}

fn changed(patch: &str) -> ChangedFiles {
    ChangedFiles {
        patch: patch.to_owned(),
        unseen: Vec::new(),
    }
}

/// A window that shows the greeting, with its four files said, and those of the farewell.
fn at_the_greeting() -> ChangeState {
    let mut change = showing(pull_request(GREETING_ROW));
    said(&mut change, GREETING_ROW, changed(GREETING_PATCH));
    said(&mut change, FAREWELL_ROW, changed(FAREWELL_PATCH));
    change
}

fn said(change: &mut ChangeState, row: &str, files: ChangedFiles) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Files {
        row: RowId::new(row),
        files,
    })
}

fn command(change: &mut ChangeState, command: ChangeCommand) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Command(command))
}

fn resized(change: &mut ChangeState, columns: u32) {
    change.handle(ChangeInput::CodeResized { columns });
}

fn files(change: &ChangeState) -> FilesView {
    match change.view() {
        ChangeView::Files(files) => files.clone(),
        other => panic!("the files of the shown row, and not {other:?}"),
    }
}

/// The path of the file I am at.
fn at(change: &ChangeState) -> String {
    files(change).diff.expect("a file I am at").path.to_string()
}

fn layout(change: &ChangeState) -> Layout {
    files(change).diff.expect("a file I am at").layout
}

fn file_rows(files: &FilesView) -> Vec<&FileView> {
    files
        .tree
        .iter()
        .filter_map(|row| match row {
            TreeRow::File(file) => Some(file),
            TreeRow::Folder { .. } => None,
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

const NEXT_AND_PREVIOUS_FILE: Hint = Hint {
    keys: &["N", "P"],
    does: "next/prev file",
    kind: HintKind::Moves,
};

#[test]
fn a_window_with_no_row_selected_shows_no_change() {
    let change = ChangeState::new();

    assert_eq!(*change.view(), ChangeView::NoSelection);
}

#[test]
fn a_row_with_no_pull_request_names_no_change() {
    let change = showing(Subject::Row {
        row: RowId::new(SCRATCH_ROW),
    });

    assert_eq!(*change.view(), ChangeView::NoPullRequest);
}

#[test]
fn a_row_whose_files_nothing_said_yet_is_waiting() {
    let change = showing(pull_request(GREETING_ROW));

    assert_eq!(*change.view(), ChangeView::Waiting);
}

#[test]
fn what_is_no_patch_is_unreadable() {
    let mut change = showing(pull_request(GREETING_ROW));

    said(
        &mut change,
        GREETING_ROW,
        changed("@@ -1 +1 @@\n-a hunk of no file\n+at all\n"),
    );

    assert_eq!(*change.view(), ChangeView::Unreadable);
}

#[test]
fn what_is_said_of_another_row_does_not_show_under_the_shown_one() {
    let mut change = showing(pull_request(GREETING_ROW));

    said(&mut change, FAREWELL_ROW, changed(FAREWELL_PATCH));

    assert_eq!(*change.view(), ChangeView::Waiting);
}

#[test]
fn files_are_listed_under_their_folders_in_the_order_the_patch_first_names_each() {
    let change = at_the_greeting();

    let files = files(&change);

    let folder = |path: &str| TreeRow::Folder {
        path: path.to_owned(),
    };
    let listed: Vec<Result<&str, &TreeRow>> = files
        .tree
        .iter()
        .map(|row| match row {
            TreeRow::File(file) => Ok(file.path.as_str()),
            folder @ TreeRow::Folder { .. } => Err(folder),
        })
        .collect();
    assert_eq!(
        listed,
        [
            Ok(README),
            Err(&folder("src")),
            Ok(GREETING),
            Ok(FAREWELL),
            Err(&folder("tests")),
            Ok(GREETING_TEST),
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
                name: "README.md".to_owned(),
                in_folder: false,
                status: FileStatus::Modified,
                added: 1,
                removed: 1,
                unseen: false,
                generated: false,
            },
            &FileView {
                path: FilePath::new(GREETING),
                name: "greeting.rs".to_owned(),
                in_folder: true,
                status: FileStatus::Modified,
                added: 2,
                removed: 1,
                unseen: false,
                generated: false,
            },
            &FileView {
                path: FilePath::new(FAREWELL),
                name: "farewell.rs".to_owned(),
                in_folder: true,
                status: FileStatus::Added,
                added: 2,
                removed: 0,
                unseen: false,
                generated: false,
            },
            &FileView {
                path: FilePath::new(GREETING_TEST),
                name: "greeting.rs".to_owned(),
                in_folder: true,
                status: FileStatus::Modified,
                added: 1,
                removed: 1,
                unseen: false,
                generated: false,
            },
        ]
    );
    assert_eq!((files.count, files.added, files.removed), (4, 6, 3));
}

#[test]
fn a_change_with_no_file_has_no_diff() {
    let mut change = showing(pull_request(GREETING_ROW));

    said(&mut change, GREETING_ROW, changed(""));

    let files = files(&change);
    assert_eq!(files.count, 0);
    assert_eq!(*files.tree, []);
    assert_eq!(files.at, None);
    assert_eq!(files.diff, None);
}

#[test]
fn a_row_opens_on_its_first_file() {
    let change = at_the_greeting();

    assert_eq!(at(&change), README);
}

#[test]
fn n_and_p_go_through_the_files_in_the_order_they_are_listed_and_stop_at_the_ends() {
    let mut change = at_the_greeting();

    command(&mut change, ChangeCommand::PreviousFile);
    assert_eq!(at(&change), README, "nothing comes before the first file");

    let mut went_to = Vec::new();
    for _ in [GREETING, FAREWELL, GREETING_TEST] {
        command(&mut change, ChangeCommand::NextFile);
        went_to.push(at(&change));
    }
    assert_eq!(went_to, [GREETING, FAREWELL, GREETING_TEST]);

    command(&mut change, ChangeCommand::NextFile);
    assert_eq!(
        at(&change),
        GREETING_TEST,
        "nothing comes after the last file"
    );

    command(&mut change, ChangeCommand::PreviousFile);
    assert_eq!(at(&change), FAREWELL);
}

#[test]
fn the_keys_n_and_p_run_next_and_previous_file_in_the_window_and_are_text_in_a_field() {
    let key = |key: &str, focus: Focus| command_for(&KEYMAP, key, focus);

    assert_eq!(key("n", Focus::Commands), Some(ChangeCommand::NextFile));
    assert_eq!(key("p", Focus::Commands), Some(ChangeCommand::PreviousFile));
    assert_eq!(key("n", Focus::Text), None);
    assert_eq!(key("p", Focus::Text), None);
}

#[test]
fn the_hints_name_n_and_p_while_the_shown_row_has_files_and_the_keys_are_in_the_window() {
    let mut change = showing(pull_request(GREETING_ROW));
    assert_eq!(change.hints(Focus::Commands), []);

    said(&mut change, GREETING_ROW, changed(GREETING_PATCH));

    assert_eq!(
        change.hints(Focus::Commands),
        [NEXT_AND_PREVIOUS_FILE, COLLAPSE]
    );
    assert_eq!(change.hints(Focus::Text), []);
}

#[test]
fn coming_to_a_file_is_said_once_with_its_row() {
    let opened = |row: &str, path: &str| ChangeEvent::FileOpened {
        row: RowId::new(row),
        path: FilePath::new(path),
    };
    let mut change = showing(pull_request(GREETING_ROW));

    assert_eq!(
        said(&mut change, GREETING_ROW, changed(GREETING_PATCH)),
        [opened(GREETING_ROW, README)],
        "a row opens on its first file"
    );
    assert_eq!(said(&mut change, FAREWELL_ROW, changed(FAREWELL_PATCH)), []);
    assert_eq!(command(&mut change, ChangeCommand::PreviousFile), []);
    assert_eq!(
        command(&mut change, ChangeCommand::NextFile),
        [opened(GREETING_ROW, GREETING)]
    );
    assert_eq!(
        show(&mut change, pull_request(FAREWELL_ROW)),
        [opened(FAREWELL_ROW, FAREWELL)]
    );
    assert_eq!(show(&mut change, Subject::Nothing), []);
    assert_eq!(
        show(&mut change, pull_request(FAREWELL_ROW)),
        [opened(FAREWELL_ROW, FAREWELL)]
    );
}

#[test]
fn the_tree_of_a_change_is_worked_out_when_its_files_arrive_and_not_when_i_move() {
    let mut change = at_the_greeting();
    let arrived = files(&change).tree;

    command(&mut change, ChangeCommand::NextFile);
    command(
        &mut change,
        ChangeCommand::LayOut {
            style: DiffStyle::Split,
        },
    );
    show(&mut change, pull_request(FAREWELL_ROW));
    show(&mut change, pull_request(GREETING_ROW));
    assert!(Arc::ptr_eq(&files(&change).tree, &arrived));

    said(&mut change, GREETING_ROW, changed(GREETING_PATCH));
    let said_again = files(&change).tree;
    assert!(!Arc::ptr_eq(&said_again, &arrived));
    assert_eq!(said_again, arrived);
}

#[test]
fn a_diff_keeps_its_key_until_it_is_laid_out_again() {
    let key = |change: &ChangeState| files(change).diff.expect("a file I am at").key;
    let mut change = at_the_greeting();
    let first = key(&change);

    command(&mut change, ChangeCommand::PreviousFile);
    resized(&mut change, NARROW);
    command(
        &mut change,
        ChangeCommand::SelectFile {
            path: FilePath::new(README),
        },
    );
    show(&mut change, pull_request(GREETING_ROW));
    said(&mut change, FAREWELL_ROW, changed(FAREWELL_PATCH));
    assert_eq!(key(&change), first, "nothing of this changes the diff");

    command(&mut change, ChangeCommand::NextFile);
    let second = key(&change);
    assert_ne!(second, first, "another file");

    resized(&mut change, SPLIT_FROM_COLUMNS);
    let third = key(&change);
    assert!(third != second && third != first, "another layout");

    command(&mut change, ChangeCommand::PreviousFile);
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
    assert!(matches!(&files.tree[at], TreeRow::File(file) if file.path.as_str() == FAREWELL));
}

#[test]
fn going_to_a_file_that_the_change_does_not_have_changes_nothing() {
    let mut change = at_the_greeting();
    command(&mut change, ChangeCommand::NextFile);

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
    command(&mut change, ChangeCommand::NextFile);
    assert_eq!(at(&change), GREETING);

    show(&mut change, pull_request(FAREWELL_ROW));
    assert_eq!(at(&change), FAREWELL);

    show(&mut change, pull_request(GREETING_ROW));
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
    command(&mut change, ChangeCommand::NextFile);

    let diff = files(&change).diff.expect("a file I am at");

    assert_eq!(diff.path.as_str(), GREETING);
    assert_eq!(diff.status, FileStatus::Modified);
    assert_eq!((diff.added, diff.removed), (2, 1));
    assert!(!diff.binary);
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
    command(&mut change, ChangeCommand::NextFile);
    command(
        &mut change,
        ChangeCommand::LayOut {
            style: DiffStyle::Split,
        },
    );

    let diff = files(&change).diff.expect("a file I am at");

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
fn the_lines_that_are_new_since_my_last_look_are_marked_and_so_is_their_file() {
    let mut change = showing(pull_request(GREETING_ROW));
    said(
        &mut change,
        GREETING_ROW,
        ChangedFiles {
            patch: GREETING_PATCH.to_owned(),
            unseen: vec![UnseenLines {
                path: FilePath::new(GREETING),
                first: 6,
                last: 6,
            }],
        },
    );
    command(&mut change, ChangeCommand::NextFile);

    let files = files(&change);

    let unseen_files: Vec<&str> = file_rows(&files)
        .into_iter()
        .filter(|file| file.unseen)
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(unseen_files, [GREETING]);
    let diff = files.diff.as_ref().expect("a file I am at");
    let unseen_lines: Vec<&str> = diff.hunks[0]
        .rows
        .iter()
        .flat_map(|row| [&row.old, &row.new])
        .flatten()
        .filter(|cell| cell.unseen)
        .map(|cell| &*cell.text)
        .collect();
    assert_eq!(
        unseen_lines,
        [FORMAT_LINE],
        "line 6 of the old file ends the function, and was there before"
    );
}

#[test]
fn every_change_of_the_fixtures_has_files_that_read() {
    for fixture in fixtures::changes() {
        let row = fixture.pull_request.to_string();
        let mut change = showing(pull_request(&row));

        said(&mut change, &row, fixture.files);

        assert!(files(&change).count > 0, "`{row}` changes a file");
    }
}

#[test]
fn every_line_that_the_fixtures_call_new_is_a_line_that_its_change_adds() {
    for fixture in fixtures::changes() {
        let row = fixture.pull_request.to_string();
        let told: u32 = fixture
            .files
            .unseen
            .iter()
            .map(|lines| lines.last - lines.first + 1)
            .sum();
        let mut change = showing(pull_request(&row));
        said(&mut change, &row, fixture.files);

        let mut marked = 0;
        for _ in 0..files(&change).count {
            let diff = files(&change).diff.expect("a file I am at");
            let cells = diff
                .hunks
                .iter()
                .flat_map(|hunk| &hunk.rows)
                .flat_map(|row| [&row.old, &row.new])
                .flatten();
            for cell in cells.filter(|cell| cell.unseen) {
                assert_eq!(cell.kind, LineKind::Added);
                marked += 1;
            }
            command(&mut change, ChangeCommand::NextFile);
        }

        assert_eq!(marked, told, "the new lines of `{row}`");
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

const EXPAND: Hint = Hint {
    keys: &["X"],
    does: "expand",
    kind: HintKind::Acts,
};

const COLLAPSE: Hint = Hint {
    keys: &["X"],
    does: "collapse",
    kind: HintKind::Acts,
};

/// A window that shows the greeting row, whose change is the one of a lockfile and its manifest.
fn at_the_lockfile() -> ChangeState {
    let mut change = showing(pull_request(GREETING_ROW));
    said(&mut change, GREETING_ROW, changed(LOCKED_PATCH));
    change
}

fn diff(change: &ChangeState) -> DiffView {
    files(change).diff.expect("a file I am at")
}

#[test]
fn a_lockfile_starts_collapsed_with_its_header_and_its_counts_and_no_lines() {
    let change = at_the_lockfile();

    let diff = diff(&change);

    assert_eq!(diff.path.as_str(), LOCKFILE);
    assert!(diff.generated);
    assert_eq!(diff.fold, Fold::Collapsed);
    assert_eq!((diff.added, diff.removed), (1, 1));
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

    command(&mut change, ChangeCommand::NextFile);

    let diff = diff(&change);
    assert_eq!(diff.path.as_str(), MANIFEST);
    assert!(!diff.generated);
    assert_eq!(diff.fold, Fold::Expanded);
    assert_eq!(diff.hunks.len(), 1);
}

#[test]
fn x_shows_the_lines_of_a_collapsed_file_and_hides_them_again() {
    let mut change = at_the_lockfile();
    assert_eq!(
        command_for(&KEYMAP, "x", Focus::Commands),
        Some(ChangeCommand::ToggleFold)
    );
    assert_eq!(command_for(&KEYMAP, "x", Focus::Text), None);
    let collapsed = diff(&change).key;

    command(&mut change, ChangeCommand::ToggleFold);
    let expanded = diff(&change);
    assert_eq!(expanded.fold, Fold::Expanded);
    assert_eq!(expanded.hunks.len(), 1);
    assert_ne!(expanded.key, collapsed, "it is another diff to draw");

    command(&mut change, ChangeCommand::ToggleFold);
    assert_eq!(diff(&change).fold, Fold::Collapsed);
    assert_eq!(diff(&change).hunks, []);
}

#[test]
fn any_file_can_be_collapsed() {
    let mut change = at_the_lockfile();
    command(&mut change, ChangeCommand::NextFile);

    command(&mut change, ChangeCommand::ToggleFold);

    let diff = diff(&change);
    assert_eq!(diff.path.as_str(), MANIFEST);
    assert_eq!(diff.fold, Fold::Collapsed);
    assert_eq!(diff.hunks, []);
}

#[test]
fn a_file_stays_as_i_folded_it_while_i_am_elsewhere_and_when_its_change_is_said_again() {
    let mut change = at_the_lockfile();
    said(&mut change, FAREWELL_ROW, changed(FAREWELL_PATCH));
    command(&mut change, ChangeCommand::ToggleFold);

    command(&mut change, ChangeCommand::NextFile);
    command(&mut change, ChangeCommand::PreviousFile);
    assert_eq!(diff(&change).fold, Fold::Expanded, "after another file");

    show(&mut change, pull_request(FAREWELL_ROW));
    show(&mut change, pull_request(GREETING_ROW));
    assert_eq!(diff(&change).fold, Fold::Expanded, "after another row");

    said(&mut change, GREETING_ROW, changed(LOCKED_PATCH));
    assert_eq!(
        diff(&change).fold,
        Fold::Expanded,
        "after it was said again"
    );

    said(&mut change, FAREWELL_ROW, changed(LOCKED_PATCH));
    show(&mut change, pull_request(FAREWELL_ROW));
    assert_eq!(
        diff(&change).fold,
        Fold::Collapsed,
        "the lockfile of another row is as its path says"
    );
}

#[test]
fn the_hints_name_x_by_what_it_does_to_the_file_i_am_at() {
    let mut change = at_the_lockfile();
    assert_eq!(
        change.hints(Focus::Commands),
        [NEXT_AND_PREVIOUS_FILE, EXPAND]
    );

    command(&mut change, ChangeCommand::ToggleFold);
    assert_eq!(
        change.hints(Focus::Commands),
        [NEXT_AND_PREVIOUS_FILE, COLLAPSE]
    );
    assert_eq!(change.hints(Focus::Text), []);

    said(&mut change, GREETING_ROW, changed(""));
    assert_eq!(
        change.hints(Focus::Commands),
        [NEXT_AND_PREVIOUS_FILE],
        "a change with no file has none to fold"
    );
}

#[test]
fn the_lockfile_of_the_fixtures_starts_collapsed() {
    let lockfiles: Vec<String> = fixtures::changes()
        .into_iter()
        .filter_map(|fixture| {
            let mut change = showing(pull_request("row"));
            said(&mut change, "row", fixture.files);
            let diff = diff(&change);
            (diff.fold == Fold::Collapsed).then(|| diff.path.to_string())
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
    let mut change = showing(pull_request(GREETING_ROW));

    said(
        &mut change,
        GREETING_ROW,
        a_new_file_of(HIGHLIGHTED_UP_TO_LINES),
    );
    assert_eq!(diff(&change).syntax, Syntax::Coloured);

    said(
        &mut change,
        GREETING_ROW,
        a_new_file_of(HIGHLIGHTED_UP_TO_LINES + 1),
    );
    let diff = diff(&change);
    assert_eq!(diff.syntax, Syntax::Plain);
    assert_eq!(diff.hunks[0].rows.len(), HIGHLIGHTED_UP_TO_LINES + 1);
}
