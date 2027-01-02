//! Every file of a change one after the other, the file tree hidden or shown, and a change as large as a pull
//! request gets, driven as the app drives the state.

use std::sync::Arc;

use komrade_control_api::StreamMessage;
use komrade_hq_change::{
    AllFiles, AllFilesRow, ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeOptions,
    ChangeState, ChangeView, Code, DiffScope, DiffStyle, DrawnRows, FileTree, FilesView, Fold, Gap,
    Gutter, HEAD_ROWS, Layout, Part, StuckHead, Subject, fixtures,
};
use komrade_hq_shell::{ChangeRef, FilePath, RowId, SelectedBy, Zoom, ZoomError};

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

/// How many rows a file of the large change takes: its head, and five hunks each under its header.
/// A hunk keeps 3 lines on each side, and removes 8 lines and adds 12, in one column one row each, and in two
/// side by side.
const LARGE_FILE_UNIFIED: usize = HEAD_ROWS + 5 * (1 + 3 + 8 + 12 + 3);
const LARGE_FILE_SPLIT: usize = HEAD_ROWS + 5 * (1 + 3 + 12 + 3);

/// How many files of the large change are lockfiles, which start collapsed: a head and a note.
const LARGE_LOCKFILES: usize = fixtures::LARGE_FILES / 50;
const COLLAPSED_FILE: usize = HEAD_ROWS + 1;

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
        subject: Subject::one(RowId::new(ROW), change_of()),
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

fn all_files(change: &ChangeState) -> AllFiles {
    match files(change).code {
        Code::AllFiles(all) => all,
        other => panic!("every file, and not {other:?}"),
    }
}

/// The path of the file I am at.
fn at(change: &ChangeState) -> String {
    let all = all_files(change);
    let head = all
        .at()
        .and_then(|at| all.head(at))
        .expect("a file I am at");
    head.path.to_string()
}

/// Every row of the diff of every file, by the path of its file and its part.
fn rows(all: &AllFiles) -> Vec<(String, Part)> {
    (0..all.rows())
        .map(|row| {
            let Some(AllFilesRow::File { file, part }) = all.row(row) else {
                panic!("a row of a file");
            };
            let head = all.head(file).expect("a file");
            (head.path.to_string(), part)
        })
        .collect()
}

#[test]
fn every_file_follows_the_one_before_each_under_its_head_and_a_collapsed_file_shows_a_note() {
    let change = showing_every_file(small());

    let all = all_files(&change);

    let row = |path: &str, part| (path.to_owned(), part);
    assert_eq!(
        rows(&all),
        [
            row(README, Part::Head),
            row(README, Part::Head),
            // The header of its hunk, its removed line and its added one.
            row(README, Part::Line(0)),
            row(README, Part::Line(1)),
            row(README, Part::Line(2)),
            row(LOCKFILE, Part::Head),
            row(LOCKFILE, Part::Head),
            row(LOCKFILE, Part::Note),
            row(GREETING, Part::Head),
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
        ]
    );
    assert_eq!(all.count(), 3);
    assert_eq!(all.head(1).expect("the lockfile").fold, Fold::Collapsed);
}

/// How high a line is here.
const LINE: f32 = 20.;

#[test]
fn the_head_of_the_file_at_the_top_stays_there_until_the_next_one_pushes_it_out() {
    let all = all_files(&showing_every_file(small()));
    // The readme has rows 0 to 4, the lockfile 5 to 7, and the greeting 8 to 18.
    for (scrolled, file, top) in [
        (0., 0, 0.),
        (30., 0, 30.),
        (60., 0, 60.),
        (70., 0, 60.),
        (99., 0, 60.),
        (100., 1, 100.),
        (130., 1, 120.),
        (160., 2, 160.),
        (300., 2, 300.),
        (350., 2, 340.),
    ] {
        let stuck = all.stuck_head(DrawnRows::default(), scrolled, LINE);
        assert_eq!(stuck, Some(StuckHead { file, top }), "at {scrolled}");
    }
    let past_the_end = all.stuck_head(DrawnRows::default(), 380., LINE);
    assert_eq!(past_the_end, None);
}

#[test]
fn the_first_line_that_i_see_under_the_head_at_the_top_stays_where_it_is() {
    let before = all_files(&showing_every_file(small()));
    let longer = PATCH.replace(
        "@@ -4,3 +4,4 @@ fn greeting() -> String {\n     let name = \"world\";\n",
        "@@ -4,3 +4,6 @@ fn greeting() -> String {\n     let name = \"world\";\n+    // One.\n+    // Two.\n",
    );
    assert_ne!(longer, PATCH);
    let after = all_files(&showing_every_file(with_patch(&longer)));

    // The head hides `let name` and the line under it, and the two new lines come between those and what I see.
    assert_eq!(
        before.row(11).and_then(AllFilesRow::part),
        Some(Part::Line(1))
    );
    assert_eq!(after.scrolled_from(&before, 220., LINE), 260.);
    assert_eq!(after.scrolled_from(&before, 225., LINE), 265.);
    // Nothing is hidden while the head is where it belongs.
    assert_eq!(after.scrolled_from(&before, 160., LINE), 160.);
}

#[test]
fn what_comes_for_a_file_that_is_gone_goes_to_the_top() {
    let before = all_files(&showing_every_file(small()));
    let from = PATCH.find("diff --git a/Cargo.lock").expect("the lockfile");
    let to = PATCH.find("diff --git a/src").expect("the greeting");
    let without = format!("{}{}", &PATCH[..from], &PATCH[to..]);
    let after = all_files(&showing_every_file(with_patch(&without)));

    let greeting = LINE * after.first_row(1).expect("the greeting") as f32;
    assert_eq!(after.scrolled_from(&before, 110., LINE), greeting);
    // The head of the greeting was in sight already, 30 points under the top.
    assert_eq!(after.scrolled_from(&before, 130., LINE), greeting - 30.);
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
        let laid_out = all_files(&every).lay_out(2).expect("the greeting");

        assert_eq!(laid_out.head, one.head);
        assert_eq!(laid_out.hunks, one.hunks);
        let lines: usize = one.hunks.iter().map(|hunk| 1 + hunk.rows.len()).sum();
        let shown = rows(&all_files(&every))
            .into_iter()
            .filter(|(path, part)| path == GREETING && matches!(part, Part::Line(_)))
            .count();
        assert_eq!(shown, lines, "a row for each line that is laid out");
    }
}

#[test]
fn a_click_in_the_tree_jumps_to_the_head_of_a_file_and_lay_nothing_out() {
    let mut change = showing_every_file(small());
    let before = all_files(&change);
    assert_eq!(before.jump().row, 0, "a change opens at its first file");

    let events = go_to(&mut change, LOCKFILE);

    let after = all_files(&change);
    assert_eq!(at(&change), LOCKFILE);
    assert_eq!(after.jump().row, after.first_row(1).expect("the lockfile"));
    assert_ne!(after.jump(), before.jump());
    assert!(
        after.lays_out_as(&before),
        "the change is not worked out again"
    );
    assert_eq!(
        events,
        [
            ChangeEvent::FileChosen,
            ChangeEvent::FileOpened {
                row: RowId::new(ROW),
                path: FilePath::new(LOCKFILE),
            }
        ],
        "a click brings the diff in front, and scrolling does not"
    );

    command(
        &mut change,
        ChangeCommand::SelectFile {
            path: FilePath::new(GREETING),
        },
    );
    assert_eq!(at(&change), GREETING);
    assert_eq!(
        all_files(&change).jump().row,
        after.first_row(2).expect("the greeting")
    );
    // The rows of the tree are the readme, the lockfile, the folder `src` and the greeting in it.
    assert_eq!(files(&change).at, Some(3), "the tree shows where I am");

    go_to(&mut change, README);
    assert_eq!(at(&change), README);
    assert_eq!(all_files(&change).jump().row, 0);
}

#[test]
fn scrolling_to_a_file_brings_me_to_it_and_the_code_stays_where_i_scrolled() {
    let mut change = showing_every_file(small());
    let before = all_files(&change);

    let events = command(
        &mut change,
        ChangeCommand::InView {
            path: FilePath::new(GREETING),
        },
    );

    assert_eq!(at(&change), GREETING);
    assert_eq!(all_files(&change).jump(), before.jump(), "no jump");
    assert_eq!(
        events,
        [ChangeEvent::FileOpened {
            row: RowId::new(ROW),
            path: FilePath::new(GREETING),
        }]
    );

    go_to(&mut change, LOCKFILE);
    assert_eq!(at(&change), LOCKFILE);
    assert_ne!(all_files(&change).jump(), before.jump(), "a click jumps");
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
    let before = all_files(&change);

    command(
        &mut change,
        ChangeCommand::ToggleFoldOf {
            path: FilePath::new(GREETING),
        },
    );

    let folded = all_files(&change);
    assert_eq!(folded.head(2).expect("the greeting").fold, Fold::Collapsed);
    assert_eq!(
        folded.jump(),
        before.jump(),
        "nothing above what I see moved"
    );
    assert_eq!(folded.rows(), before.rows() - 9 + 1);

    command(&mut change, ChangeCommand::ToggleFold);

    let opened = all_files(&change);
    assert_eq!(opened.head(1).expect("the lockfile").fold, Fold::Expanded);
    assert_ne!(opened.jump(), before.jump());
    assert_eq!(
        opened.jump().row,
        opened.first_row(1).expect("the lockfile")
    );
    assert_eq!(rows(&opened)[7], (LOCKFILE.to_owned(), Part::Line(0)));
}

#[test]
fn the_tree_and_every_file_are_options_that_are_said_when_i_choose_them_and_a_window_starts_on() {
    let mut change = showing(ChangeOptions::default(), small());
    assert_eq!(files(&change).options, ChangeOptions::default());

    let hidden = command(&mut change, ChangeCommand::ToggleFileTree);
    let every = command(&mut change, ChangeCommand::ToggleScope);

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
    assert_eq!(change.options(), chosen);
    assert_eq!(files(&change).options, chosen);
    assert!(matches!(files(&change).code, Code::AllFiles(_)));

    let next_run = showing(chosen, small());
    assert_eq!(files(&next_run).options, chosen);
    assert!(matches!(files(&next_run).code, Code::AllFiles(_)));

    command(&mut change, ChangeCommand::ToggleScope);
    assert!(matches!(files(&change).code, Code::File(_)));
}

#[test]
fn the_large_change_counts_its_rows_from_what_was_worked_out_when_it_arrived_in_either_layout() {
    let mut change = showing_every_file(large());
    let lockfile_rows = LARGE_LOCKFILES * COLLAPSED_FILE;
    let other_files = fixtures::LARGE_FILES - LARGE_LOCKFILES;

    let unified = all_files(&change);
    command(
        &mut change,
        ChangeCommand::LayOut {
            style: DiffStyle::Split,
        },
    );
    let split = all_files(&change);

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
    let all = all_files(&change);

    for top in [0, all.rows() / 2, all.rows() - ROWS_IN_SIGHT] {
        let in_sight = top..top + ROWS_IN_SIGHT;

        let files = all.files_in(in_sight.clone());

        assert!(
            files.len() <= 2,
            "{ROWS_IN_SIGHT} rows show at most two files of {LARGE_FILE_UNIFIED} rows, and not {files:?}"
        );
        for row in in_sight {
            let file = all.row(row).and_then(AllFilesRow::file).expect("a file");
            assert!(files.contains(&file));
        }
        let laid_out = all.lay_out(files.start).expect("a file");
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
    assert_eq!(all.row(all.rows()), None);
    assert_eq!(all.files_in(all.rows()..all.rows() + 1), 0..0);
}

#[test]
fn jumping_through_the_large_change_works_out_nothing_of_it_again() {
    let mut change = showing_every_file(large());
    let opened = all_files(&change);
    let tree = files(&change).tree.rows;

    for file in 1..fixtures::LARGE_FILES {
        let path = opened.lay_out(file).expect("a file").head.path.clone();
        command(&mut change, ChangeCommand::SelectFile { path });
    }

    let at_the_end = all_files(&change);
    let last = fixtures::LARGE_FILES - 1;
    assert_eq!(at_the_end.at(), Some(last));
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
    let every = all_files(&change);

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
        all_files(&small).head(2).expect("the greeting").gutter,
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
    let room = CODE_COLUMNS - 2 - 5;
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
fn a_line_with_tabs_is_scrolled_to_its_end_as_it_is_drawn() {
    let long = format!("+\tab\t{}", "x".repeat(92));
    let patch = format!(
        "diff --git a/long.go b/long.go\n--- a/long.go\n+++ b/long.go\n@@ -1,1 +1,2 @@\n one\n{long}\n"
    );
    let mut change = showing(ChangeOptions::default(), with_patch(&patch));
    change.handle(ChangeInput::CodeResized {
        columns: CODE_COLUMNS,
    });
    command(&mut change, ChangeCommand::Sideways { by: 1_000 });

    // The first tab is four letters wide, and the second one two.
    let room = CODE_COLUMNS - 2 - 5;
    assert_eq!(files(&change).sideways, 4 + 2 + 2 + 92 - room);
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
    assert_eq!(change.options().zoom, Zoom::ACTUAL);
    assert_eq!(command(&mut change, ChangeCommand::ZoomReset), []);

    for _ in Zoom::STEPS {
        command(&mut change, ChangeCommand::ZoomIn);
    }
    let largest = *Zoom::STEPS.last().expect("sizes");
    assert_eq!(change.options().zoom.percent(), largest);
    assert_eq!(command(&mut change, ChangeCommand::ZoomIn), [], "no larger");
}

#[test]
fn a_zoom_is_one_of_the_sizes_of_the_code() {
    assert_eq!(Zoom::try_from(125).map(Zoom::percent), Ok(125));
    assert_eq!(Zoom::try_from(105), Err(ZoomError { percent: 105 }));
}

#[test]
fn the_head_stays_at_the_top_for_as_long_as_an_answer_under_the_last_line_of_its_file() {
    let all = all_files(&showing_every_file(small()));
    let second = all.first_row(1).expect("the second file");
    let is_a_line = |row: &usize| match all.row(*row) {
        Some(AllFilesRow::File { part, .. }) => match part {
            Part::Line(_) => true,
            Part::Head | Part::Note => false,
        },
        Some(AllFilesRow::Change { .. } | AllFilesRow::NoFiles { .. } | AllFilesRow::Gap)
        | None => false,
    };
    let after = (0..second).rev().find(is_a_line);
    let after = after.expect("the first file has lines");
    let drawn = DrawnRows {
        gap: Some(Gap { after, rows: 10 }),
    };

    // Half of the answer is above the top.
    let scrolled = LINE * (after + 6) as f32;
    let stuck = all.stuck_head(drawn, scrolled, LINE).expect("a head");
    assert_eq!((stuck.file, stuck.top), (0, scrolled));

    // Without it that is far into the files after it.
    let below = all.stuck_head(DrawnRows::default(), scrolled, LINE);
    assert!(below.is_none_or(|it| it.file > 0));
}
