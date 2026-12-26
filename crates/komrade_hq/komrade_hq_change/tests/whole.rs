//! Every file of a change one after the other, the file tree hidden or shown, and a change as large as a pull
//! request gets, driven as the app drives the state.

use std::sync::Arc;

use komrade_control_api::StreamMessage;
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeOptions, ChangeState, ChangeView,
    Code, CodeZoom, CodeZoomError, DiffScope, DiffStyle, FileTree, FilesView, Fold, Gutter, Layout,
    Part, Subject, WholeDiff, WholeRow, fixtures,
};
use komrade_hq_shell::{ChangeRef, FilePath, RowId, SelectedBy};

const ROW: &str = "worktree:/work/acme/widgets/greeting";

const README: &str = "README.md";
const LOCKFILE: &str = "Cargo.lock";
const GREETING: &str = "src/greeting.rs";

/// A change of three files: one line of the readme replaced, the lockfile that a tool wrote, and one line of
/// `src/greeting.rs` replaced by two, under two hunks.
const PATCH: &str = "\
diff --git a/README.md b/README.md
--- a/README.md
+++ b/README.md
@@ -1 +1 @@
-# Greetings
+# Greetings, and farewells
diff --git a/Cargo.lock b/Cargo.lock
--- a/Cargo.lock
+++ b/Cargo.lock
@@ -1 +1 @@
-version = 3
+version = 4
diff --git a/src/greeting.rs b/src/greeting.rs
--- a/src/greeting.rs
+++ b/src/greeting.rs
@@ -4,3 +4,4 @@ fn greeting() -> String {
     let name = \"world\";
-    format!(\"hello {name}\")
+    let greeting = \"good morning\";
+    format!(\"{greeting} {name}\")
 }
@@ -20 +21 @@ fn farewell() {
-    bye()
+    goodbye()
";

/// How many rows a file of the large change takes: its head, five hunks each under its header, and the gap after
/// it. A hunk keeps 3 lines on each side, and removes 8 lines and adds 12, in one column one row each, and in two
/// side by side.
const LARGE_FILE_UNIFIED: usize = 1 + 5 * (1 + 3 + 8 + 12 + 3) + 1;
const LARGE_FILE_SPLIT: usize = 1 + 5 * (1 + 3 + 12 + 3) + 1;

/// How many files of the large change are lockfiles, which start collapsed: a head, a note and a gap.
const LARGE_LOCKFILES: usize = fixtures::LARGE_FILES / 50;
const COLLAPSED_FILE: usize = 3;

/// How many rows of code a window shows at most: a tall window of rows of 20 points.
const ROWS_IN_SIGHT: usize = 60;

fn change_of() -> ChangeRef {
    ChangeRef {
        repository: "example.com/acme/widgets".parse().expect("a repository"),
        branch: "feature/greeting".to_owned(),
    }
}

/// A window that shows every file, of the change whose first message is `message`.
fn showing_every_file(message: ChangeMessage) -> ChangeState {
    showing(
        ChangeOptions {
            scope: DiffScope::AllFiles,
            ..ChangeOptions::default()
        },
        message,
    )
}

fn showing(options: ChangeOptions, message: ChangeMessage) -> ChangeState {
    let mut change = ChangeState::with_options(options);
    change.handle(ChangeInput::Show {
        subject: Subject::Change {
            row: RowId::new(ROW),
            change: change_of(),
        },
        by: SelectedBy::Me,
    });
    change.handle(ChangeInput::Content {
        change: change_of(),
        message: Box::new(message),
    });
    change
}

/// The first message of the stream of the change of [`PATCH`], as the fixtures write one.
fn small() -> ChangeMessage {
    let mut fixture = fixtures::changes().remove(0);
    let StreamMessage::Snapshot(snapshot) = &mut fixture.message else {
        panic!("the fixture starts with a snapshot");
    };
    let komrade_review_api::ChangeFiles::Ready(at) = &mut snapshot.state.files else {
        panic!("the fixture has files");
    };
    at.files.truncate(1);
    at.files[0].patch = PATCH.to_owned();
    fixture.message
}

fn large() -> ChangeMessage {
    fixtures::large(fixtures::LARGE_FILES, fixtures::LARGE_LINES_PER_FILE)
}

fn command(change: &mut ChangeState, command: ChangeCommand) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Command(command))
}

/// Goes to the file at `path`, as a click in the file tree does.
fn go_to(change: &mut ChangeState, path: &str) -> Vec<ChangeEvent> {
    let path = FilePath::new(path);
    command(change, ChangeCommand::SelectFile { path })
}

fn files(change: &ChangeState) -> FilesView {
    match change.view() {
        ChangeView::Files(files) => (**files).clone(),
        other => panic!("the files of the shown row, and not {other:?}"),
    }
}

fn whole(change: &ChangeState) -> WholeDiff {
    match files(change).code {
        Code::Whole(whole) => whole,
        other => panic!("every file, and not {other:?}"),
    }
}

/// The path of the file I am at.
fn at(change: &ChangeState) -> String {
    let whole = whole(change);
    let head = whole.head(whole.at()).expect("a file I am at");
    head.path.to_string()
}

/// Every row of the whole diff, by the path of its file and its part.
fn rows(whole: &WholeDiff) -> Vec<(String, Part)> {
    (0..whole.rows())
        .map(|row| {
            let WholeRow { file, part } = whole.row(row).expect("a row");
            let head = whole.head(file).expect("a file");
            (head.path.to_string(), part)
        })
        .collect()
}

#[test]
fn every_file_follows_the_one_before_each_under_its_head_and_a_collapsed_file_shows_a_note() {
    let change = showing_every_file(small());

    let whole = whole(&change);

    let row = |path: &str, part| (path.to_owned(), part);
    assert_eq!(
        rows(&whole),
        [
            row(README, Part::Head),
            // The header of its hunk, its removed line and its added one.
            row(README, Part::Line(0)),
            row(README, Part::Line(1)),
            row(README, Part::Line(2)),
            row(README, Part::Gap),
            row(LOCKFILE, Part::Head),
            row(LOCKFILE, Part::Note),
            row(LOCKFILE, Part::Gap),
            row(GREETING, Part::Head),
            row(GREETING, Part::Line(0)),
            row(GREETING, Part::Line(1)),
            row(GREETING, Part::Line(2)),
            row(GREETING, Part::Line(3)),
            row(GREETING, Part::Line(4)),
            row(GREETING, Part::Line(5)),
            row(GREETING, Part::Line(6)),
            row(GREETING, Part::Line(7)),
            row(GREETING, Part::Line(8)),
            row(GREETING, Part::Gap),
        ]
    );
    assert_eq!(whole.count(), 3);
    assert_eq!(whole.head(1).expect("the lockfile").fold, Fold::Collapsed);
}

#[test]
fn a_file_among_every_file_is_laid_out_as_it_is_alone() {
    let mut alone = showing(ChangeOptions::default(), small());
    command(
        &mut alone,
        ChangeCommand::SelectFile {
            path: FilePath::new(GREETING),
        },
    );
    let mut every = showing_every_file(small());
    for style in [DiffStyle::Unified, DiffStyle::Split] {
        command(&mut alone, ChangeCommand::LayOut { style });
        command(&mut every, ChangeCommand::LayOut { style });

        let one = files(&alone).code.file().cloned().expect("the greeting");
        let laid_out = whole(&every).lay_out(2).expect("the greeting");

        assert_eq!(laid_out.head, one.head);
        assert_eq!(laid_out.hunks, one.hunks);
        let lines: usize = one.hunks.iter().map(|hunk| 1 + hunk.rows.len()).sum();
        let shown = rows(&whole(&every))
            .into_iter()
            .filter(|(path, part)| path == GREETING && matches!(part, Part::Line(_)))
            .count();
        assert_eq!(shown, lines, "a row for each line that is laid out");
    }
}

#[test]
fn a_click_in_the_tree_jumps_to_the_head_of_a_file_and_lay_nothing_out() {
    let mut change = showing_every_file(small());
    let before = whole(&change);
    assert_eq!(before.jump().row, 0, "a change opens at its first file");

    let events = go_to(&mut change, LOCKFILE);

    let after = whole(&change);
    assert_eq!(at(&change), LOCKFILE);
    assert_eq!(after.jump().row, after.first_row(1).expect("the lockfile"));
    assert_ne!(after.jump(), before.jump());
    assert!(
        after.lays_out_as(&before),
        "the change is not worked out again"
    );
    assert_eq!(
        events,
        [ChangeEvent::FileOpened {
            row: RowId::new(ROW),
            path: FilePath::new(LOCKFILE),
        }]
    );

    command(
        &mut change,
        ChangeCommand::SelectFile {
            path: FilePath::new(GREETING),
        },
    );
    assert_eq!(at(&change), GREETING);
    assert_eq!(
        whole(&change).jump().row,
        after.first_row(2).expect("the greeting")
    );
    // The rows of the tree are the readme, the lockfile, the folder `src` and the greeting in it.
    assert_eq!(files(&change).at, Some(3), "the tree shows where I am");

    go_to(&mut change, README);
    assert_eq!(at(&change), README);
    assert_eq!(whole(&change).jump().row, 0);
}

#[test]
fn scrolling_to_a_file_brings_me_to_it_and_the_code_stays_where_i_scrolled() {
    let mut change = showing_every_file(small());
    let before = whole(&change);

    let events = command(
        &mut change,
        ChangeCommand::InView {
            path: FilePath::new(GREETING),
        },
    );

    assert_eq!(at(&change), GREETING);
    assert_eq!(whole(&change).jump(), before.jump(), "no jump");
    assert_eq!(
        events,
        [ChangeEvent::FileOpened {
            row: RowId::new(ROW),
            path: FilePath::new(GREETING),
        }]
    );

    go_to(&mut change, LOCKFILE);
    assert_eq!(at(&change), LOCKFILE);
    assert_ne!(whole(&change).jump(), before.jump(), "a click jumps");
}

#[test]
fn the_file_in_view_counts_only_among_every_file() {
    let mut change = showing(ChangeOptions::default(), small());

    command(
        &mut change,
        ChangeCommand::InView {
            path: FilePath::new(GREETING),
        },
    );

    let diff = files(&change).code.file().cloned().expect("a file I am at");
    assert_eq!(diff.head.path.as_str(), README);
}

#[test]
fn a_click_on_the_head_of_a_file_below_folds_it_and_the_code_stays_and_x_folds_the_file_i_am_at_and_jumps_to_its_head()
 {
    let mut change = showing_every_file(small());
    command(
        &mut change,
        ChangeCommand::InView {
            path: FilePath::new(LOCKFILE),
        },
    );
    let before = whole(&change);

    command(
        &mut change,
        ChangeCommand::ToggleFoldOf {
            path: FilePath::new(GREETING),
        },
    );

    let folded = whole(&change);
    assert_eq!(folded.head(2).expect("the greeting").fold, Fold::Collapsed);
    assert_eq!(
        folded.jump(),
        before.jump(),
        "nothing above what I see moved"
    );
    assert_eq!(folded.rows(), before.rows() - 9 + 1);

    command(&mut change, ChangeCommand::ToggleFold);

    let opened = whole(&change);
    assert_eq!(opened.head(1).expect("the lockfile").fold, Fold::Expanded);
    assert_ne!(opened.jump(), before.jump());
    assert_eq!(
        opened.jump().row,
        opened.first_row(1).expect("the lockfile")
    );
    assert_eq!(rows(&opened)[6], (LOCKFILE.to_owned(), Part::Line(0)));
}

#[test]
fn the_tree_and_every_file_are_options_that_are_said_when_i_choose_them_and_a_window_starts_on() {
    let mut change = showing(ChangeOptions::default(), small());
    assert_eq!(files(&change).options, ChangeOptions::default());

    let hidden = command(&mut change, ChangeCommand::ToggleFileTree);
    let every = command(&mut change, ChangeCommand::ToggleScope);
    let again = command(
        &mut change,
        ChangeCommand::Scope {
            scope: DiffScope::AllFiles,
        },
    );

    let chosen = ChangeOptions {
        file_tree: FileTree::Hidden,
        scope: DiffScope::AllFiles,
        ..ChangeOptions::default()
    };
    let only_the_tree = ChangeOptions {
        file_tree: FileTree::Hidden,
        ..ChangeOptions::default()
    };
    assert_eq!(hidden, [ChangeEvent::OptionsChanged(only_the_tree)]);
    assert_eq!(every, [ChangeEvent::OptionsChanged(chosen)]);
    assert_eq!(again, [], "it shows every file already");
    assert_eq!(change.options(), chosen);
    assert_eq!(files(&change).options, chosen);
    assert!(matches!(files(&change).code, Code::Whole(_)));

    let next_run = showing(chosen, small());
    assert_eq!(files(&next_run).options, chosen);
    assert!(matches!(files(&next_run).code, Code::Whole(_)));

    command(&mut change, ChangeCommand::ToggleScope);
    assert!(matches!(files(&change).code, Code::File(_)));
}

#[test]
fn the_large_change_counts_its_rows_from_what_was_worked_out_when_it_arrived_in_either_layout() {
    let mut change = showing_every_file(large());
    let lockfile_rows = LARGE_LOCKFILES * COLLAPSED_FILE;
    let other_files = fixtures::LARGE_FILES - LARGE_LOCKFILES;

    let unified = whole(&change);
    command(
        &mut change,
        ChangeCommand::LayOut {
            style: DiffStyle::Split,
        },
    );
    let split = whole(&change);

    assert_eq!(unified.count(), fixtures::LARGE_FILES);
    assert_eq!(unified.layout(), Layout::Unified);
    assert_eq!(
        unified.rows(),
        other_files * LARGE_FILE_UNIFIED + lockfile_rows
    );
    assert_eq!(split.layout(), Layout::Split);
    assert_eq!(split.rows(), other_files * LARGE_FILE_SPLIT + lockfile_rows);
    let ChangeView::Files(files) = change.view() else {
        panic!("files");
    };
    assert_eq!(files.count, fixtures::LARGE_FILES);
    assert_eq!(
        (files.added + files.removed) as usize,
        fixtures::LARGE_FILES * fixtures::LARGE_LINES_PER_FILE
    );
}

#[test]
fn a_frame_of_the_large_change_touches_only_the_files_in_sight() {
    let change = showing_every_file(large());
    let whole = whole(&change);

    for top in [0, whole.rows() / 2, whole.rows() - ROWS_IN_SIGHT] {
        let in_sight = top..top + ROWS_IN_SIGHT;

        let files = whole.files_in(in_sight.clone());

        assert!(
            files.len() <= 2,
            "{ROWS_IN_SIGHT} rows show at most two files of {LARGE_FILE_UNIFIED} rows, and not {files:?}"
        );
        for row in in_sight {
            let WholeRow { file, .. } = whole.row(row).expect("a row");
            assert!(files.contains(&file));
        }
        let laid_out = whole.lay_out(files.start).expect("a file");
        assert!(
            laid_out
                .hunks
                .iter()
                .map(|hunk| hunk.rows.len())
                .sum::<usize>()
                < LARGE_FILE_UNIFIED,
            "laying out a file lays out that file alone"
        );
    }
    assert_eq!(whole.row(whole.rows()), None);
    assert_eq!(whole.files_in(whole.rows()..whole.rows() + 1), 0..0);
}

#[test]
fn jumping_through_the_large_change_works_out_nothing_of_it_again() {
    let mut change = showing_every_file(large());
    let opened = whole(&change);
    let tree = files(&change).tree.rows;

    for file in 1..fixtures::LARGE_FILES {
        let path = opened.lay_out(file).expect("a file").head.path.clone();
        command(&mut change, ChangeCommand::SelectFile { path });
    }

    let at_the_end = whole(&change);
    let last = fixtures::LARGE_FILES - 1;
    assert_eq!(at_the_end.at(), last);
    assert_eq!(
        at_the_end.jump().row,
        opened.first_row(last).expect("the last file")
    );
    assert!(at_the_end.lays_out_as(&opened));
    assert!(Arc::ptr_eq(&files(&change).tree.rows, &tree));
    assert!(
        files(&change).code.file().is_none(),
        "no diff is laid out by the state"
    );
}

/// A change of a file that it made, of 120 lines, one that it removed, of 9, and one with a line of 100 characters.
fn made_removed_and_long() -> ChangeMessage {
    let made: String = (1..=120).map(|line| format!("+line {line}\n")).collect();
    let removed: String = (1..=9).map(|line| format!("-line {line}\n")).collect();
    let long = "x".repeat(LONG_LINE);
    let patch = format!(
        "diff --git a/made.rs b/made.rs\nnew file mode 100644\n--- /dev/null\n+++ b/made.rs\n@@ -0,0 +1,120 @@\n{made}\
         diff --git a/removed.rs b/removed.rs\ndeleted file mode 100644\n--- a/removed.rs\n+++ /dev/null\n@@ -1,9 +0,0 @@\n{removed}\
         diff --git a/long.rs b/long.rs\n--- a/long.rs\n+++ b/long.rs\n@@ -1 +1 @@\n-short\n+{long}\n"
    );
    with_patch(&patch)
}

/// How many characters the long line of [`made_removed_and_long`] has.
const LONG_LINE: usize = 100;

/// How many columns the code has room for in the tests that scroll it sideways.
const CODE_COLUMNS: u32 = 60;

/// The first message of the stream of a change whose diff is `patch`.
fn with_patch(patch: &str) -> ChangeMessage {
    let mut message = small();
    let StreamMessage::Snapshot(snapshot) = &mut message else {
        panic!("a snapshot");
    };
    let komrade_review_api::ChangeFiles::Ready(at) = &mut snapshot.state.files else {
        panic!("files");
    };
    at.files[0].patch = patch.to_owned();
    message
}

#[test]
fn a_column_of_numbers_is_as_wide_as_its_widest_number_and_a_made_or_removed_file_has_one_side() {
    let change = showing_every_file(made_removed_and_long());
    let every = whole(&change);

    let gutter = |file| every.head(file).expect("a file").gutter;

    assert_eq!(
        gutter(0),
        Gutter {
            old: None,
            new: Some(3)
        },
        "a made file has no old side, and 120 has three digits"
    );
    assert_eq!(
        gutter(1),
        Gutter {
            old: Some(1),
            new: None
        }
    );
    assert_eq!(
        gutter(2),
        Gutter {
            old: Some(1),
            new: Some(1)
        }
    );
    let small = showing_every_file(small());
    assert_eq!(
        whole(&small).head(2).expect("the greeting").gutter,
        Gutter {
            old: Some(2),
            new: Some(2)
        },
        "its last hunk ends at line 20 of the old file and 21 of the new"
    );
}

#[test]
fn the_code_scrolls_sideways_up_to_the_end_of_its_longest_line_and_a_file_alone_starts_at_the_left()
{
    let mut change = showing(ChangeOptions::default(), made_removed_and_long());
    change.handle(ChangeInput::CodeResized {
        columns: CODE_COLUMNS,
    });
    command(
        &mut change,
        ChangeCommand::SelectFile {
            path: FilePath::new("long.rs"),
        },
    );

    command(&mut change, ChangeCommand::Sideways { by: 1_000 });

    // The room next to two columns of one digit, a sign and the padding around them.
    let room = CODE_COLUMNS - 2 - 4;
    let furthest = LONG_LINE as u32 - room;
    assert_eq!(files(&change).sideways, furthest);

    command(&mut change, ChangeCommand::Sideways { by: -3 });
    assert_eq!(files(&change).sideways, furthest - 3);
    command(&mut change, ChangeCommand::Sideways { by: -1_000 });
    assert_eq!(files(&change).sideways, 0);

    command(&mut change, ChangeCommand::Sideways { by: 7 });
    go_to(&mut change, "removed.rs");
    assert_eq!(
        files(&change).sideways,
        0,
        "another file alone starts at the left"
    );

    command(&mut change, ChangeCommand::ToggleScope);
    command(&mut change, ChangeCommand::Sideways { by: 7 });
    go_to(&mut change, "long.rs");
    assert_eq!(
        files(&change).sideways,
        7,
        "every file scrolls sideways together, as wide as the longest line of the change"
    );
}

#[test]
fn a_change_whose_lines_fit_does_not_scroll_sideways() {
    let mut change = showing(ChangeOptions::default(), small());
    change.handle(ChangeInput::CodeResized {
        columns: CODE_COLUMNS,
    });

    command(&mut change, ChangeCommand::Sideways { by: 5 });

    assert_eq!(files(&change).sideways, 0);
}

#[test]
fn zooming_goes_through_the_sizes_of_the_code_and_is_said_when_it_changes() {
    let mut change = showing(ChangeOptions::default(), small());

    let larger = command(&mut change, ChangeCommand::ZoomIn);
    assert_eq!(change.options().zoom.percent(), 110);
    assert_eq!(
        larger,
        [ChangeEvent::OptionsChanged(change.options())],
        "the app keeps it"
    );

    command(&mut change, ChangeCommand::ZoomOut);
    command(&mut change, ChangeCommand::ZoomOut);
    assert_eq!(change.options().zoom.percent(), 90);
    assert_eq!(files(&change).options.zoom, change.options().zoom);

    command(&mut change, ChangeCommand::ZoomReset);
    assert_eq!(change.options().zoom, CodeZoom::ACTUAL);
    assert_eq!(command(&mut change, ChangeCommand::ZoomReset), []);

    for _ in CodeZoom::STEPS {
        command(&mut change, ChangeCommand::ZoomIn);
    }
    let largest = *CodeZoom::STEPS.last().expect("sizes");
    assert_eq!(change.options().zoom.percent(), largest);
    assert_eq!(command(&mut change, ChangeCommand::ZoomIn), [], "no larger");
}

#[test]
fn a_zoom_is_one_of_the_sizes_of_the_code() {
    assert_eq!(CodeZoom::try_from(125).map(CodeZoom::percent), Ok(125));
    assert_eq!(CodeZoom::try_from(105), Err(CodeZoomError { percent: 105 }));
}
