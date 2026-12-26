//! Selecting the code with the mouse and copying it, in one column and in two, of one file and of every file,
//! driven as the app drives the state.

use std::time::Instant;

use komrade_control_api::StreamMessage;
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeOptions, ChangeState, ChangeView,
    Code, CodePoint, CodeZoom, DiffScope, DiffStyle, FilesView, Gesture, Part, Press, Side,
    Subject, fixtures,
};
use komrade_hq_shell::{ChangeRef, FilePath, Focus, RowId, SelectedBy};

const ROW: &str = "worktree:/work/acme/widgets/greeting";

/// One file: one line replaced by two under one hunk, and one line replaced under another.
///
/// In one column its rows are: the header of the first hunk, `let name`, `hello` removed, `let greeting` and
/// `format!` added, `}`, the header of the second hunk, `bye()` removed and `goodbye()` added.
/// In two: the header, `let name` on both sides, `hello` next to `let greeting`, nothing next to `format!`, `}`,
/// the header, and `bye()` next to `goodbye()`.
const GREETING: &str = "\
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

/// Three files: the readme, the lockfile that a tool wrote, which starts collapsed, and the greeting.
const THREE_FILES: &str = "\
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
";

fn change_of() -> ChangeRef {
    ChangeRef {
        repository: "example.com/acme/widgets".parse().expect("a repository"),
        branch: "feature/greeting".to_owned(),
    }
}

/// The first message of the stream of a change whose diff is `patch`.
fn message(patch: &str) -> ChangeMessage {
    let mut fixture = fixtures::changes().remove(0);
    let StreamMessage::Snapshot(snapshot) = &mut fixture.message else {
        panic!("the fixture starts with a snapshot");
    };
    let komrade_review_api::ChangeFiles::Ready(at) = &mut snapshot.state.files else {
        panic!("the fixture has files");
    };
    at.files.truncate(1);
    at.files[0].patch = patch.to_owned();
    fixture.message
}

fn showing(scope: DiffScope, style: DiffStyle, message: ChangeMessage) -> ChangeState {
    let mut change = ChangeState::with_options(ChangeOptions {
        scope,
        ..ChangeOptions::default()
    });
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
    command(&mut change, ChangeCommand::LayOut { style });
    change
}

fn the_greeting(style: DiffStyle) -> ChangeState {
    showing(DiffScope::OneFile, style, message(GREETING))
}

fn command(change: &mut ChangeState, command: ChangeCommand) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Command(command))
}

fn files(change: &ChangeState) -> &FilesView {
    match change.view() {
        ChangeView::Files(files) => files,
        other => panic!("the files of the shown row, and not {other:?}"),
    }
}

fn at(row: usize, side: Side, column: usize) -> CodePoint {
    CodePoint { row, side, column }
}

/// Presses the mouse at `from`, drags it to `to` and lets go of it.
fn drag(change: &mut ChangeState, from: CodePoint, to: CodePoint) {
    command(
        change,
        ChangeCommand::Press {
            at: from,
            press: Press::Place,
        },
    );
    command(change, ChangeCommand::Drag { to });
    command(change, ChangeCommand::Release);
}

/// What copying puts on the clipboard, when it puts something there.
fn copied(change: &mut ChangeState) -> Option<String> {
    let events = command(change, ChangeCommand::Copy);
    match &events[..] {
        [] => None,
        [ChangeEvent::Copied { text }] => Some(text.clone()),
        other => panic!("copying says what was copied, and not {other:?}"),
    }
}

#[test]
fn dragging_over_lines_selects_from_where_i_pressed_to_where_i_let_go_and_copies_the_code_alone() {
    let mut change = the_greeting(DiffStyle::Unified);

    drag(
        &mut change,
        at(1, Side::Unified, 8),
        at(3, Side::Unified, 18),
    );

    assert_eq!(
        copied(&mut change).as_deref(),
        Some("name = \"world\";\n    format!(\"hello {name}\")\n    let greeting =")
    );
}

#[test]
fn a_selection_over_the_header_of_a_hunk_holds_no_header() {
    let mut change = the_greeting(DiffStyle::Unified);

    drag(
        &mut change,
        at(8, Side::Unified, usize::MAX),
        at(5, Side::Unified, 0),
    );

    assert_eq!(
        copied(&mut change).as_deref(),
        Some("}\n    bye()\n    goodbye()"),
        "dragged upwards, from the end of the last line"
    );
}

#[test]
fn in_two_columns_a_selection_stays_on_the_side_it_started_on() {
    let mut change = the_greeting(DiffStyle::Split);

    drag(
        &mut change,
        at(1, Side::Old, 0),
        at(6, Side::New, usize::MAX),
    );

    let selection = files(&change).selection.expect("a selection");
    assert_eq!(selection.side(), Side::Old);
    assert_eq!(selection.head().side, Side::Old);
    assert_eq!(
        copied(&mut change).as_deref(),
        Some("    let name = \"world\";\n    format!(\"hello {name}\")\n}\n    bye()"),
        "a row with nothing on the old side adds nothing"
    );

    drag(&mut change, at(2, Side::New, 4), at(3, Side::New, 11));
    assert_eq!(
        copied(&mut change).as_deref(),
        Some("let greeting = \"good morning\";\n    format!")
    );
}

#[test]
fn a_point_on_the_side_that_the_layout_has_not_is_on_the_one_it_has() {
    let mut change = the_greeting(DiffStyle::Unified);

    drag(&mut change, at(1, Side::Old, 4), at(1, Side::Old, 8));

    assert_eq!(
        files(&change).selection.map(|selection| selection.side()),
        Some(Side::Unified)
    );
    assert_eq!(copied(&mut change).as_deref(), Some("let "));
}

#[test]
fn twice_selects_a_word_and_three_times_a_line() {
    let mut change = the_greeting(DiffStyle::Unified);

    command(
        &mut change,
        ChangeCommand::Press {
            at: at(3, Side::Unified, 10),
            press: Press::Word,
        },
    );
    assert_eq!(copied(&mut change).as_deref(), Some("greeting"));

    command(
        &mut change,
        ChangeCommand::Press {
            at: at(7, Side::Unified, 2),
            press: Press::Line,
        },
    );
    assert_eq!(copied(&mut change).as_deref(), Some("    bye()"));
    assert_eq!(
        files(&change)
            .selection
            .map(|selection| selection.gesture()),
        Some(Gesture::Done),
        "a word or a line does not follow the mouse"
    );
}

#[test]
fn shift_and_a_press_runs_the_selection_from_where_it_started_to_there() {
    let mut change = the_greeting(DiffStyle::Unified);

    drag(
        &mut change,
        at(1, Side::Unified, 4),
        at(1, Side::Unified, 7),
    );
    command(
        &mut change,
        ChangeCommand::Press {
            at: at(2, Side::Unified, 10),
            press: Press::Extend,
        },
    );
    command(&mut change, ChangeCommand::Release);

    assert_eq!(
        copied(&mut change).as_deref(),
        Some("let name = \"world\";\n    format")
    );
}

#[test]
fn the_selection_follows_the_mouse_only_while_its_button_is_down() {
    let mut change = the_greeting(DiffStyle::Unified);

    drag(
        &mut change,
        at(1, Side::Unified, 4),
        at(1, Side::Unified, 7),
    );
    command(
        &mut change,
        ChangeCommand::Drag {
            to: at(5, Side::Unified, 1),
        },
    );

    assert_eq!(copied(&mut change).as_deref(), Some("let"));
}

#[test]
fn a_press_alone_selects_nothing_and_nothing_is_copied() {
    let mut change = the_greeting(DiffStyle::Unified);

    assert_eq!(copied(&mut change), None, "nothing is selected");

    command(
        &mut change,
        ChangeCommand::Press {
            at: at(1, Side::Unified, 4),
            press: Press::Place,
        },
    );
    command(&mut change, ChangeCommand::Release);

    assert_eq!(copied(&mut change), None);
}

#[test]
fn copying_is_offered_while_something_is_selected() {
    let mut change = the_greeting(DiffStyle::Unified);
    let offers_copy = |change: &ChangeState| {
        change
            .hints(Focus::Commands)
            .iter()
            .any(|hint| hint.keys == ["⌘C"])
    };

    assert!(!offers_copy(&change));

    drag(
        &mut change,
        at(1, Side::Unified, 4),
        at(1, Side::Unified, 7),
    );
    assert!(offers_copy(&change));
}

#[test]
fn scrolling_sideways_and_zooming_keep_the_selection_and_laying_the_code_out_anew_ends_it() {
    let mut change = the_greeting(DiffStyle::Unified);
    drag(
        &mut change,
        at(1, Side::Unified, 4),
        at(2, Side::Unified, 10),
    );
    let selected = files(&change).selection;

    change.handle(ChangeInput::CodeResized { columns: 40 });
    command(&mut change, ChangeCommand::Sideways { by: 5 });
    command(&mut change, ChangeCommand::ZoomIn);
    assert_ne!(files(&change).options.zoom, CodeZoom::ACTUAL);
    assert_eq!(files(&change).selection, selected);

    command(
        &mut change,
        ChangeCommand::LayOut {
            style: DiffStyle::Split,
        },
    );
    assert_eq!(files(&change).selection, None);
}

#[test]
fn select_all_selects_every_line_of_the_file() {
    let mut change = the_greeting(DiffStyle::Split);

    command(&mut change, ChangeCommand::SelectAll);

    assert_eq!(
        copied(&mut change).as_deref(),
        Some(
            "    let name = \"world\";\n    let greeting = \"good morning\";\n    format!(\"{greeting} {name}\")\n}\n    goodbye()"
        ),
        "on the new side, in two columns"
    );
}

#[test]
fn among_every_file_a_selection_runs_over_the_heads_of_files_and_a_collapsed_file() {
    let mut change = showing(
        DiffScope::AllFiles,
        DiffStyle::Unified,
        message(THREE_FILES),
    );
    let Code::Whole(whole) = &files(&change).code else {
        panic!("every file");
    };
    let readme_removed = whole.first_row(0).expect("the readme") + 2;
    let name = whole.first_row(2).expect("the greeting") + 2;
    assert_eq!(
        whole.row(name).map(|row| row.part),
        Some(Part::Line(1)),
        "the line after the header of its first hunk"
    );

    drag(
        &mut change,
        at(readme_removed, Side::Unified, 2),
        at(name, Side::Unified, usize::MAX),
    );

    assert_eq!(
        copied(&mut change).as_deref(),
        Some("Greetings\n# Greetings, and farewells\n    let name = \"world\";")
    );

    command(
        &mut change,
        ChangeCommand::SelectFile {
            path: FilePath::new("Cargo.lock"),
        },
    );
    assert!(
        files(&change).selection.is_some(),
        "going to another file among every file moves no row"
    );
}

#[test]
fn every_line_of_a_change_as_large_as_a_pull_request_gets_is_copied_at_once() {
    let mut change = showing(
        DiffScope::AllFiles,
        DiffStyle::Unified,
        fixtures::large(fixtures::LARGE_FILES, fixtures::LARGE_LINES_PER_FILE),
    );
    command(&mut change, ChangeCommand::SelectAll);

    let started = Instant::now();
    let text = copied(&mut change).expect("every line");
    let took = started.elapsed();

    // A file of the large change has five hunks of 26 lines, and its lockfiles start collapsed.
    let expanded = fixtures::LARGE_FILES - fixtures::LARGE_FILES / 50;
    assert_eq!(text.split('\n').count(), expanded * 5 * 26);
    assert!(!text.contains("@@"), "no header of a hunk");
    assert!(took.as_secs() < 2, "copying 100,000 lines took {took:?}");
}
