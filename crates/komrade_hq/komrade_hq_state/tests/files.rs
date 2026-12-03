//! The files of the selected row and the diff of the file I am at, driven as the shell drives the state.

use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_state::{
    ChangeView, ChangedFiles, CodeCell, CodeRow, Command, DiffStyle, FileStatus, FileView,
    FilesView, Focus, Hint, Hq, Input, Layout, LineKind, LineRange, SPLIT_FROM_COLUMNS, TreeRow,
    UnseenLines, fixtures,
};
use komrade_review_api::{Attachment, Checks, Group, Inbox, PullRequest, Row, Timestamp};

const WIDGETS: &str = "example.com/acme/widgets";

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

fn morning() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

/// A row of a worktree with an open pull request.
fn row_with_pull_request(id: &str, number: u64) -> Row {
    Row {
        id: id.to_owned(),
        title: id.to_owned(),
        badges: Vec::new(),
        attachments: vec![Attachment::PullRequest(PullRequest {
            number,
            title: id.to_owned(),
            author: "dev".to_owned(),
            draft: false,
            head_commit: "0".repeat(40),
            checks: Checks::default(),
            updated_at: morning(),
            url: format!("https://{WIDGETS}/pull/{number}"),
            concern: None,
        })],
        children: Vec::new(),
    }
}

/// A row of a worktree with nothing attached.
fn plain_row(id: &str) -> Row {
    Row {
        id: id.to_owned(),
        title: id.to_owned(),
        badges: Vec::new(),
        attachments: Vec::new(),
        children: Vec::new(),
    }
}

/// A window that holds `rows` in one group, as the first snapshot of a stream brought them.
fn holding(rows: Vec<Row>) -> Hq {
    let mut hq = Hq::new();
    let snapshot = StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::new(1),
        state: Inbox {
            sources: Vec::new(),
            groups: vec![Group {
                id: "project:acme/widgets".to_owned(),
                title: Some("acme/widgets".to_owned()),
                rows,
            }],
        },
    });
    hq.handle(Input::Review(snapshot), morning());
    hq
}

fn changed(patch: &str) -> ChangedFiles {
    ChangedFiles {
        patch: patch.to_owned(),
        unseen: Vec::new(),
    }
}

/// A window whose selected row is the greeting, with its four files said.
fn at_the_greeting() -> Hq {
    let mut hq = holding(vec![
        row_with_pull_request(GREETING_ROW, 7),
        row_with_pull_request(FAREWELL_ROW, 8),
    ]);
    said(&mut hq, GREETING_ROW, changed(GREETING_PATCH));
    said(&mut hq, FAREWELL_ROW, changed(FAREWELL_PATCH));
    hq
}

fn said(hq: &mut Hq, row: &str, files: ChangedFiles) {
    let effects = hq.handle(
        Input::Files {
            row: row.to_owned(),
            files,
        },
        morning(),
    );
    assert_eq!(effects, [], "what a row changes asks nothing of the shell");
}

fn command(hq: &mut Hq, command: Command) {
    let effects = hq.handle(Input::Command(command), morning());
    assert_eq!(
        effects,
        [],
        "a command of the files asks nothing of the shell"
    );
}

fn resized(hq: &mut Hq, columns: u32) {
    let effects = hq.handle(Input::CodeResized { columns }, morning());
    assert_eq!(
        effects,
        [],
        "the width of the code asks nothing of the shell"
    );
}

fn files(hq: &Hq) -> FilesView {
    match hq.view().change {
        ChangeView::Files(files) => files,
        other => panic!("the files of the selected row, and not {other:?}"),
    }
}

/// The path of the file I am at.
fn at(hq: &Hq) -> String {
    files(hq).diff.expect("a file I am at").path
}

fn layout(hq: &Hq) -> Layout {
    files(hq).diff.expect("a file I am at").layout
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
        text: text.to_owned(),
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
};

#[test]
fn a_window_with_no_row_selected_shows_no_change() {
    let hq = Hq::new();

    assert_eq!(hq.view().change, ChangeView::NoSelection);
}

#[test]
fn a_row_with_no_pull_request_names_no_change() {
    let hq = holding(vec![plain_row(SCRATCH_ROW)]);

    assert_eq!(hq.view().change, ChangeView::NoPullRequest);
}

#[test]
fn a_row_whose_files_nothing_said_yet_is_waiting() {
    let hq = holding(vec![row_with_pull_request(GREETING_ROW, 7)]);

    assert_eq!(hq.view().change, ChangeView::Waiting);
}

#[test]
fn what_is_no_patch_is_unreadable() {
    let mut hq = holding(vec![row_with_pull_request(GREETING_ROW, 7)]);

    said(
        &mut hq,
        GREETING_ROW,
        changed("@@ -1 +1 @@\n-a hunk of no file\n+at all\n"),
    );

    assert_eq!(hq.view().change, ChangeView::Unreadable);
}

#[test]
fn what_is_said_of_another_row_does_not_show_under_the_selected_one() {
    let mut hq = holding(vec![
        row_with_pull_request(GREETING_ROW, 7),
        row_with_pull_request(FAREWELL_ROW, 8),
    ]);

    said(&mut hq, FAREWELL_ROW, changed(FAREWELL_PATCH));

    assert_eq!(hq.view().change, ChangeView::Waiting);
}

#[test]
fn files_are_listed_under_their_folders_in_the_order_the_patch_first_names_each() {
    let hq = at_the_greeting();

    let files = files(&hq);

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
    let hq = at_the_greeting();

    let files = files(&hq);

    assert_eq!(
        file_rows(&files),
        [
            &FileView {
                path: README.to_owned(),
                name: "README.md".to_owned(),
                in_folder: false,
                status: FileStatus::Modified,
                added: 1,
                removed: 1,
                selected: true,
                unseen: false,
            },
            &FileView {
                path: GREETING.to_owned(),
                name: "greeting.rs".to_owned(),
                in_folder: true,
                status: FileStatus::Modified,
                added: 2,
                removed: 1,
                selected: false,
                unseen: false,
            },
            &FileView {
                path: FAREWELL.to_owned(),
                name: "farewell.rs".to_owned(),
                in_folder: true,
                status: FileStatus::Added,
                added: 2,
                removed: 0,
                selected: false,
                unseen: false,
            },
            &FileView {
                path: GREETING_TEST.to_owned(),
                name: "greeting.rs".to_owned(),
                in_folder: true,
                status: FileStatus::Modified,
                added: 1,
                removed: 1,
                selected: false,
                unseen: false,
            },
        ]
    );
    assert_eq!((files.count, files.added, files.removed), (4, 6, 3));
}

#[test]
fn a_change_with_no_file_has_no_diff() {
    let mut hq = holding(vec![row_with_pull_request(GREETING_ROW, 7)]);

    said(&mut hq, GREETING_ROW, changed(""));

    let files = files(&hq);
    assert_eq!(files.count, 0);
    assert_eq!(files.tree, []);
    assert_eq!(files.diff, None);
}

#[test]
fn a_row_opens_on_its_first_file() {
    let hq = at_the_greeting();

    assert_eq!(at(&hq), README);
}

#[test]
fn n_and_p_go_through_the_files_in_the_order_they_are_listed_and_stop_at_the_ends() {
    let mut hq = at_the_greeting();

    command(&mut hq, Command::PreviousFile);
    assert_eq!(at(&hq), README, "nothing comes before the first file");

    let mut went_to = Vec::new();
    for _ in [GREETING, FAREWELL, GREETING_TEST] {
        command(&mut hq, Command::NextFile);
        went_to.push(at(&hq));
    }
    assert_eq!(went_to, [GREETING, FAREWELL, GREETING_TEST]);

    command(&mut hq, Command::NextFile);
    assert_eq!(at(&hq), GREETING_TEST, "nothing comes after the last file");

    command(&mut hq, Command::PreviousFile);
    assert_eq!(at(&hq), FAREWELL);
}

#[test]
fn the_keys_n_and_p_run_next_and_previous_file_in_the_list_and_are_text_in_the_search() {
    let mut hq = at_the_greeting();

    assert_eq!(hq.command_for("n"), Some(Command::NextFile));
    assert_eq!(hq.command_for("p"), Some(Command::PreviousFile));

    command(&mut hq, Command::OpenSearch);
    assert_eq!(hq.focus(), Focus::Search);
    assert_eq!(hq.command_for("n"), None);
    assert_eq!(hq.command_for("p"), None);
}

#[test]
fn the_hints_name_n_and_p_while_the_selected_row_has_files() {
    let mut hq = holding(vec![row_with_pull_request(GREETING_ROW, 7)]);
    assert!(!hq.view().hints.contains(&NEXT_AND_PREVIOUS_FILE));

    said(&mut hq, GREETING_ROW, changed(GREETING_PATCH));

    assert!(hq.view().hints.contains(&NEXT_AND_PREVIOUS_FILE));
}

#[test]
fn a_file_that_is_listed_can_be_gone_to_by_its_path() {
    let mut hq = at_the_greeting();

    command(
        &mut hq,
        Command::SelectFile {
            path: FAREWELL.to_owned(),
        },
    );

    assert_eq!(at(&hq), FAREWELL);
    let files = files(&hq);
    let selected: Vec<&str> = file_rows(&files)
        .into_iter()
        .filter(|file| file.selected)
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(selected, [FAREWELL]);
}

#[test]
fn going_to_a_file_that_the_change_does_not_have_changes_nothing() {
    let mut hq = at_the_greeting();
    command(&mut hq, Command::NextFile);

    command(
        &mut hq,
        Command::SelectFile {
            path: "src/nowhere.rs".to_owned(),
        },
    );

    assert_eq!(at(&hq), GREETING);
}

#[test]
fn another_row_opens_on_its_own_first_file_and_so_does_the_first_one_again() {
    let mut hq = at_the_greeting();
    command(&mut hq, Command::NextFile);
    assert_eq!(at(&hq), GREETING);

    command(&mut hq, Command::NextRow);
    assert_eq!(at(&hq), FAREWELL);

    command(&mut hq, Command::PreviousRow);
    assert_eq!(at(&hq), README);
}

#[test]
fn a_diff_is_in_one_column_until_the_code_is_wide_enough_for_two() {
    let mut hq = at_the_greeting();
    assert_eq!(
        layout(&hq),
        Layout::Unified,
        "nobody said how wide the code is"
    );

    resized(&mut hq, NARROW);
    assert_eq!(layout(&hq), Layout::Unified);

    resized(&mut hq, SPLIT_FROM_COLUMNS);
    assert_eq!(layout(&hq), Layout::Split);

    resized(&mut hq, NARROW);
    assert_eq!(layout(&hq), Layout::Unified);
}

#[test]
fn a_diff_that_i_lay_out_in_two_columns_stays_so_in_narrow_code() {
    let mut hq = at_the_greeting();
    resized(&mut hq, NARROW);

    command(
        &mut hq,
        Command::LayOut {
            style: DiffStyle::Split,
        },
    );

    assert_eq!(layout(&hq), Layout::Split);
}

#[test]
fn a_diff_that_i_lay_out_in_one_column_stays_so_in_wide_code() {
    let mut hq = at_the_greeting();
    resized(&mut hq, SPLIT_FROM_COLUMNS);

    command(
        &mut hq,
        Command::LayOut {
            style: DiffStyle::Unified,
        },
    );
    assert_eq!(layout(&hq), Layout::Unified);

    command(
        &mut hq,
        Command::LayOut {
            style: DiffStyle::SplitWhenWide,
        },
    );
    assert_eq!(layout(&hq), Layout::Split);
}

#[test]
fn the_diff_of_a_file_in_one_column_has_every_line_on_a_row_of_its_own() {
    let mut hq = at_the_greeting();
    command(&mut hq, Command::NextFile);

    let diff = files(&hq).diff.expect("a file I am at");

    assert_eq!(diff.path, GREETING);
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
    let mut hq = at_the_greeting();
    command(&mut hq, Command::NextFile);
    command(
        &mut hq,
        Command::LayOut {
            style: DiffStyle::Split,
        },
    );

    let diff = files(&hq).diff.expect("a file I am at");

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
    let mut hq = holding(vec![row_with_pull_request(GREETING_ROW, 7)]);
    said(
        &mut hq,
        GREETING_ROW,
        ChangedFiles {
            patch: GREETING_PATCH.to_owned(),
            unseen: vec![UnseenLines {
                path: GREETING.to_owned(),
                first: 6,
                last: 6,
            }],
        },
    );
    command(&mut hq, Command::NextFile);

    let files = files(&hq);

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
        .map(|cell| cell.text.as_str())
        .collect();
    assert_eq!(
        unseen_lines,
        [FORMAT_LINE],
        "line 6 of the old file ends the function, and was there before"
    );
}

#[test]
fn every_pull_request_of_the_fixtures_has_files_that_read_and_no_other_row_has() {
    let said_of: Vec<String> = fixtures::files().into_iter().map(|(row, _)| row).collect();
    let mut hq = Hq::new();
    hq.handle(Input::Review(fixtures::snapshot()), fixtures::as_of());
    for (row, files) in fixtures::files() {
        said(&mut hq, &row, files);
    }

    let rows: Vec<(String, bool)> = hq
        .view()
        .inbox
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| (row.id.clone(), row.number.is_some()))
        .collect();
    for (row, has_pull_request) in &rows {
        command(&mut hq, Command::SelectRow { row: row.clone() });
        match (hq.view().change, has_pull_request) {
            (ChangeView::Files(files), true) => assert!(files.count > 0, "`{row}` changes a file"),
            (ChangeView::NoPullRequest, false) => {}
            (change, _) => panic!("`{row}` shows {change:?}"),
        }
    }
    let with_pull_request = rows.iter().filter(|(_, has)| *has).count();
    assert_eq!(said_of.len(), with_pull_request);
}

#[test]
fn every_line_that_the_fixtures_call_new_is_a_line_that_its_change_adds() {
    let mut hq = Hq::new();
    hq.handle(Input::Review(fixtures::snapshot()), fixtures::as_of());
    for (row, changed) in fixtures::files() {
        let told: u32 = changed
            .unseen
            .iter()
            .map(|lines| lines.last - lines.first + 1)
            .sum();
        said(&mut hq, &row, changed);
        command(&mut hq, Command::SelectRow { row: row.clone() });

        let mut marked = 0;
        for _ in 0..files(&hq).count {
            let diff = files(&hq).diff.expect("a file I am at");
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
            command(&mut hq, Command::NextFile);
        }

        assert_eq!(marked, told, "the new lines of `{row}`");
    }
}
