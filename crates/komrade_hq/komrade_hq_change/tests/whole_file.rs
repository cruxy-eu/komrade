//! Opening a file of a change whole, and going back to its diff.

use komrade_control_api::StreamMessage;
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeOptions, ChangeState, ChangeView,
    Code, CodePoint, DiffScope, DiffStyle, Extent, FilesView, Fold, HEAD_ROWS, InSight, NotRead,
    Press, Side, Subject, fixtures,
};
use komrade_hq_shell::{ChangeRef, FilePath, Focus, RowId, SelectedBy, Toast, ToastTone};
use komrade_review_api::{ChangeFiles, FileAtHead, FileText, FilesAtHead, ReadFileError};

const NOTES: &str = "notes.txt";
const MADE: &str = "made.txt";
const GONE: &str = "gone.txt";
const OTHER: &str = "other.txt";

/// `notes.txt` has 40 lines after the change: line 10 is another one, and line 31 is new.
const PATCH: &str = "\
diff --git a/notes.txt b/notes.txt
--- a/notes.txt
+++ b/notes.txt
@@ -9,3 +9,3 @@
 line 9
-line ten
+line 10
 line 11
@@ -30,2 +30,3 @@ section
 line 30
+line 31
 line 32
diff --git a/made.txt b/made.txt
new file mode 100644
--- /dev/null
+++ b/made.txt
@@ -0,0 +1 @@
+made
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
--- a/gone.txt
+++ /dev/null
@@ -1 +0,0 @@
-gone
";

/// How high a line is, in points.
const LINE: f32 = 20.;

fn change_of() -> ChangeRef {
    ChangeRef {
        repository: "example.com/acme/widgets".parse().expect("a repository"),
        branch: "feature/notes".to_owned(),
    }
}

/// The first message of the stream of a change that does `patch`, at `head`.
fn message(patch: &str, head: &str) -> ChangeMessage {
    let mut message = fixtures::changes().remove(0).message;
    let at = files_in(&mut message);
    at.head = head.to_owned();
    at.files.truncate(1);
    at.files[0].patch = patch.to_owned();
    message
}

fn files_in(message: &mut ChangeMessage) -> &mut FilesAtHead {
    let StreamMessage::Snapshot(snapshot) = message else {
        panic!("the fixture starts with a snapshot");
    };
    let ChangeFiles::Ready(at) = &mut snapshot.state.files else {
        panic!("the fixture has files");
    };
    at
}

/// A window that shows `scope` in `style`, at `notes.txt` of [`PATCH`].
fn showing(scope: DiffScope, style: DiffStyle) -> ChangeState {
    showing_what_does(PATCH, scope, style)
}

/// A window that shows `scope` in `style`, at `notes.txt` of a change that does `patch`. Other files at the same head are
/// not taken in, so a test of another patch starts here.
fn showing_what_does(patch: &str, scope: DiffScope, style: DiffStyle) -> ChangeState {
    let mut change = ChangeState::with_options(ChangeOptions {
        scope,
        ..ChangeOptions::default()
    });
    change.handle(ChangeInput::Show {
        subject: Subject::one(RowId::new("worktree:/work/notes"), change_of()),
        by: SelectedBy::Me,
    });
    says(&mut change, message(patch, "1111"));
    command(&mut change, ChangeCommand::LayOut { style });
    go_to(&mut change, NOTES);
    change
}

fn one_file() -> ChangeState {
    showing(DiffScope::OneFile, DiffStyle::Unified)
}

fn says(change: &mut ChangeState, message: ChangeMessage) {
    change.handle(ChangeInput::Content {
        change: change_of(),
        message: Box::new(message),
    });
}

fn command(change: &mut ChangeState, command: ChangeCommand) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::Command(command))
}

fn go_to(change: &mut ChangeState, path: &str) {
    let path = FilePath::new(path);
    command(change, ChangeCommand::SelectFile { path });
}

fn text() -> FileAtHead {
    let lines: Vec<String> = (1..=40).map(|number| format!("line {number}\n")).collect();
    FileAtHead::Text {
        text: FileText::new(lines.concat()),
    }
}

fn answers(
    change: &mut ChangeState,
    head: &str,
    read: Result<FileAtHead, NotRead>,
) -> Vec<ChangeEvent> {
    answers_of(change, NOTES, head, read)
}

fn answers_of(
    change: &mut ChangeState,
    path: &str,
    head: &str,
    read: Result<FileAtHead, NotRead>,
) -> Vec<ChangeEvent> {
    change.handle(ChangeInput::FileRead {
        change: change_of(),
        head: head.to_owned(),
        path: FilePath::new(path),
        read,
    })
}

/// Opens `notes.txt` whole by `opening`, which has to ask for it.
fn open_by(change: &mut ChangeState, opening: ChangeCommand) {
    let asked = ChangeEvent::WholeFileAsked {
        change: change_of(),
        head: "1111".to_owned(),
        path: FilePath::new(NOTES),
    };
    assert_eq!(command(change, opening), [asked]);
    answers(change, "1111", Ok(text()));
    assert_eq!(extent(change), Extent::Whole);
}

fn files(change: &ChangeState) -> &FilesView {
    match change.view() {
        ChangeView::Files(files) => files,
        other => panic!("the files of the shown row, and not {other:?}"),
    }
}

fn extent(change: &ChangeState) -> Extent {
    files(change).code.head().expect("a file").extent
}

/// The numbers of the lines after the change that the code of the one file shows.
fn new_numbers(change: &ChangeState) -> Vec<u32> {
    let diff = files(change).code.file().expect("one file");
    let new = diff.lines().flatten().filter_map(|row| row.new.as_ref());
    new.map(|cell| cell.number).collect()
}

/// The row of the line `number` after the change of `notes.txt`.
fn row_of(code: &Code, number: u32) -> usize {
    row_in(code, NOTES, number)
}

/// The row of the line `number` after the change of the file at `path`.
fn row_in(code: &Code, path: &str, number: u32) -> usize {
    let place = |diff: &komrade_hq_change::DiffView| {
        diff.lines().position(|row| {
            let new = row.and_then(|row| row.new.as_ref());
            new.is_some_and(|cell| cell.number == number)
        })
    };
    let row = match code {
        Code::NoFile => None,
        Code::File(diff) => place(diff),
        Code::AllFiles(whole) => (0..whole.count()).find_map(|file| {
            let head = whole.head(file)?;
            let is_it = head.path_in_repository.as_str() == path;
            let first = whole.first_row(file).filter(|_| is_it)?;
            Some(first + HEAD_ROWS + place(&whole.lay_out(file)?)?)
        }),
    };
    row.expect("the code shows the line")
}

/// How far the code is scrolled down now, when the last frame showed `drawn`, `scrolled` down in code of 30 lines.
fn scrolled(change: &ChangeState, drawn: &Code, scrolled: f32) -> f32 {
    let height = 30. * LINE;
    files(change).scrolled_from(drawn, InSight { scrolled, height }, LINE)
}

/// What the code shows now.
fn drawn(change: &ChangeState) -> Code {
    files(change).code.clone()
}

/// How far the line `number` is under the top of the code.
fn height_of(change: &ChangeState, number: u32, scrolled: f32) -> f32 {
    row_of(&files(change).code, number) as f32 * LINE - scrolled
}

/// [`PATCH`] after a push that puts two lines above line 9.
fn with_two_lines_above() -> String {
    PATCH
        .replace("@@ -9,3 +9,3 @@\n", "@@ -9,3 +9,5 @@\n+one\n+two\n")
        .replace("+30,3 @@", "+32,3 @@")
}

/// Selects the line `number` after the change of the file at `path`, and copies it.
fn copy_line(change: &mut ChangeState, path: &str, number: u32) -> Vec<ChangeEvent> {
    let at = CodePoint {
        row: row_in(&files(change).code, path, number),
        side: Side::Unified,
        column: 0,
    };
    let press = Press::Line;
    command(change, ChangeCommand::Press { at, press });
    command(change, ChangeCommand::Copy)
}

fn toast(events: Vec<ChangeEvent>) -> Toast {
    match <[ChangeEvent; 1]>::try_from(events) {
        Ok([ChangeEvent::Say(toast)]) => toast,
        other => panic!("one toast, and not {other:?}"),
    }
}

#[test]
fn a_file_that_i_open_has_every_line_with_the_changes_among_them_and_the_same_key_goes_back() {
    let mut change = one_file();
    let diff = new_numbers(&change);
    assert_eq!(diff, [9, 10, 11, 30, 31, 32]);

    let key = change.command_for("w", Focus::Commands);
    let key = key.expect("W opens a file whole");
    open_by(&mut change, key.clone());

    assert_eq!(new_numbers(&change), (1..=40).collect::<Vec<u32>>());
    let head = files(&change).code.head().expect("a file");
    assert_eq!((head.added, head.removed), (2, 1));
    let shown = files(&change).code.file().expect("one file");
    let removed = shown.lines().flatten().filter(|row| row.new.is_none());
    let removed: Vec<&str> = removed
        .filter_map(|row| Some(&*row.old.as_ref()?.text))
        .collect();
    assert_eq!(removed, ["line ten"]);

    assert_eq!(command(&mut change, key), []);
    assert_eq!(new_numbers(&change), diff);
}

#[test]
fn the_line_under_the_header_that_i_click_stays_at_its_height() {
    for scope in [DiffScope::OneFile, DiffScope::AllFiles] {
        for style in [DiffStyle::Unified, DiffStyle::Split] {
            let mut change = showing(scope, style);
            let row = row_of(&files(&change).code, 30) - 1;
            let before = height_of(&change, 30, 0.);
            let diff = drawn(&change);

            open_by(&mut change, ChangeCommand::ToggleWholeAt { row });

            let now = scrolled(&change, &diff, 0.);
            assert_eq!(height_of(&change, 30, now), before, "{scope:?} {style:?}");
        }
    }
}

#[test]
fn what_i_see_first_stays_at_its_height_when_i_press_the_key_and_when_i_press_it_again() {
    for scope in [DiffScope::OneFile, DiffScope::AllFiles] {
        let mut change = showing(scope, DiffStyle::Unified);
        // The code starts at the header of the first hunk, or at the head of the file among the others.
        let rows_above = match scope {
            DiffScope::OneFile => 1,
            DiffScope::AllFiles => 1 + HEAD_ROWS,
        };
        let start = (row_of(&files(&change).code, 9) - rows_above) as f32 * LINE;
        let before = height_of(&change, 9, start);
        let diff = drawn(&change);

        open_by(&mut change, ChangeCommand::ToggleWhole);
        let opened = scrolled(&change, &diff, start);
        assert_eq!(height_of(&change, 9, opened), before, "{scope:?}");

        let whole = drawn(&change);
        command(&mut change, ChangeCommand::ToggleWhole);
        assert_eq!(scrolled(&change, &whole, opened), start, "{scope:?}");
    }
}

#[test]
fn an_answer_that_comes_after_i_changed_my_mind_or_after_a_push_opens_nothing() {
    let mut change = one_file();
    command(&mut change, ChangeCommand::ToggleWhole);
    assert_eq!(command(&mut change, ChangeCommand::ToggleWhole), []);
    assert_eq!(answers(&mut change, "1111", Ok(text())), []);
    assert_eq!(extent(&change), Extent::Changes);

    command(&mut change, ChangeCommand::ToggleWhole);
    says(&mut change, message(PATCH, "2222"));
    assert_eq!(answers(&mut change, "1111", Ok(text())), []);
    assert_eq!(extent(&change), Extent::Changes);
}

#[test]
fn a_file_is_its_diff_again_when_its_change_has_another_head() {
    let mut change = one_file();
    open_by(&mut change, ChangeCommand::ToggleWhole);

    says(&mut change, message(PATCH, "2222"));

    assert_eq!(extent(&change), Extent::Changes);
}

#[test]
fn a_file_stays_whole_while_i_look_at_another_one() {
    let mut change = one_file();
    open_by(&mut change, ChangeCommand::ToggleWhole);
    go_to(&mut change, MADE);
    assert_eq!(extent(&change), Extent::Changes);

    go_to(&mut change, NOTES);

    assert_eq!(extent(&change), Extent::Whole);
}

#[test]
fn a_collapsed_file_that_i_open_whole_shows_its_lines() {
    let mut change = one_file();
    command(&mut change, ChangeCommand::ToggleFold);
    open_by(&mut change, ChangeCommand::ToggleWhole);
    let fold = |change: &ChangeState| files(change).code.head().expect("a file").fold;
    assert_eq!(fold(&change), Fold::Expanded);

    // Collapsed again, it is still whole when I open it.
    command(&mut change, ChangeCommand::ToggleFold);
    assert_eq!(command(&mut change, ChangeCommand::ToggleWhole), []);
    assert_eq!(fold(&change), Fold::Expanded);
    assert_eq!(extent(&change), Extent::Whole);
}

#[test]
fn what_i_selected_stays_selected_when_the_file_opens_and_not_when_it_closes() {
    let mut change = one_file();
    let row = row_of(&files(&change).code, 10);
    let at = CodePoint {
        row,
        side: Side::Unified,
        column: 0,
    };
    let press = Press::Line;
    command(&mut change, ChangeCommand::Press { at, press });
    let copied = ChangeEvent::Copied {
        text: "line 10".to_owned(),
    };
    let before = command(&mut change, ChangeCommand::Copy);
    assert_eq!(before, std::slice::from_ref(&copied));

    open_by(&mut change, ChangeCommand::ToggleWhole);
    assert_eq!(command(&mut change, ChangeCommand::Copy), [copied]);

    command(&mut change, ChangeCommand::ToggleWhole);
    assert_eq!(files(&change).selection, None);
}

#[test]
fn a_file_that_does_not_open_keeps_its_diff_and_says_why() {
    let refused = |error| Err(NotRead::Refused(error));
    let path = NOTES.to_owned();
    let head = "1111".to_owned();
    let not_served = "the daemon is older than this app".to_owned();
    for (read, tone, why) in [
        (
            Ok(FileAtHead::Binary { bytes: 2048 }),
            ToastTone::Warning,
            "It is binary, of 2.0 KiB.",
        ),
        (
            Ok(FileAtHead::TooLarge {
                bytes: 5 << 20,
                most: 4 << 20,
            }),
            ToastTone::Warning,
            "It is 5.0 MiB, and a file of more than 4.0 MiB is not read.",
        ),
        (
            Ok(FileAtHead::SymbolicLink {
                target: "docs/notes.txt".to_owned(),
            }),
            ToastTone::Warning,
            "It is a symbolic link to docs/notes.txt.",
        ),
        (
            Ok(FileAtHead::Submodule {
                commit: "abcd".to_owned(),
            }),
            ToastTone::Warning,
            "It is a submodule, another repository at the commit abcd.",
        ),
        (
            refused(ReadFileError::NoSuchFile { path }),
            ToastTone::Failed,
            "The head of the change has no file there.",
        ),
        (
            refused(ReadFileError::NotHeld { head }),
            ToastTone::Failed,
            "Review does not have this head of the change any more.",
        ),
        (
            Err(NotRead::NotAnswered { reason: not_served }),
            ToastTone::Failed,
            "the daemon is older than this app",
        ),
        (
            Ok(FileAtHead::Text {
                text: FileText::new("another file\n"),
            }),
            ToastTone::Failed,
            "What review read is not the file that this diff is about.",
        ),
    ] {
        let mut change = one_file();
        command(&mut change, ChangeCommand::ToggleWhole);

        let said = toast(answers(&mut change, "1111", read));

        assert_eq!(said.title, "notes.txt does not open whole");
        assert_eq!((said.tone, said.reason.as_str()), (tone, why));
        assert_eq!(extent(&change), Extent::Changes);
        let again = command(&mut change, ChangeCommand::ToggleWhole);
        assert!(matches!(again[..], [ChangeEvent::WholeFileAsked { .. }]));
        let opened = answers(&mut change, "1111", Ok(text()));
        assert_eq!(opened, [ChangeEvent::Unsay(said.about)]);
    }
}

#[test]
fn a_file_that_the_change_made_or_deleted_says_that_its_diff_is_all_there_is() {
    for path in [MADE, GONE] {
        let mut change = one_file();
        go_to(&mut change, path);

        let said = toast(command(&mut change, ChangeCommand::ToggleWhole));

        assert_eq!(said.tone, ToastTone::Warning);
        assert!(said.reason.contains("every line"), "{}", said.reason);
    }
}

#[test]
fn what_i_see_stays_when_two_files_open_before_one_frame() {
    let of_notes = &PATCH[..PATCH.find("diff --git a/made").expect("another file")];
    let two = [of_notes, &of_notes.replace(NOTES, OTHER)].concat();
    let mut change = showing_what_does(&two, DiffScope::AllFiles, DiffStyle::Unified);
    let diff = drawn(&change);
    let start = row_in(&diff, OTHER, 30) as f32 * LINE;

    for path in [NOTES, OTHER] {
        go_to(&mut change, path);
        command(&mut change, ChangeCommand::ToggleWhole);
    }
    for path in [NOTES, OTHER] {
        answers_of(&mut change, path, "1111", Ok(text()));
    }

    // The head that stays at the top hides two lines: line 30 and the one after it.
    let now = scrolled(&change, &diff, start - HEAD_ROWS as f32 * LINE);
    let line = row_in(&files(&change).code, OTHER, 30) as f32 * LINE;
    assert_eq!(line - now, HEAD_ROWS as f32 * LINE);
}

#[test]
fn the_line_that_i_clicked_stays_when_something_else_is_said_before_the_next_frame() {
    let mut change = one_file();
    let diff = drawn(&change);
    let before = height_of(&change, 30, 0.);
    let row = row_of(&diff, 30) - 1;
    open_by(&mut change, ChangeCommand::ToggleWholeAt { row });

    let mut viewed = message(PATCH, "1111");
    files_in(&mut viewed).marks.viewed = vec![NOTES.to_owned()];
    says(&mut change, viewed);
    let head = files(&change).code.head().expect("a file");
    assert!(head.stands.is_viewed, "it was drawn again");

    let now = scrolled(&change, &diff, 0.);
    assert_eq!(height_of(&change, 30, now), before);
}

#[test]
fn what_i_read_of_one_file_stays_after_a_push() {
    let longer = with_two_lines_above();
    let mut change = one_file();
    let diff = drawn(&change);
    let start = row_of(&diff, 30) as f32 * LINE;

    says(&mut change, message(&longer, "2222"));

    let now = scrolled(&change, &diff, start);
    assert_eq!(height_of(&change, 32, now), 0., "it is line 32 now");
    assert_eq!(
        scrolled(&change, &diff, 0.),
        0.,
        "the start stays the start"
    );
}

#[test]
fn going_back_from_a_line_that_the_diff_lacks_goes_to_the_nearest_one_whatever_it_says() {
    let mut change = one_file();
    command(&mut change, ChangeCommand::ToggleWhole);
    let lines: String = (1..=40)
        .map(|number| match number {
            // It says what a line of the other hunk does.
            14 => "line 30\n".to_owned(),
            _ => format!("line {number}\n"),
        })
        .collect();
    let read = FileAtHead::Text {
        text: FileText::new(lines),
    };
    answers(&mut change, "1111", Ok(read));
    let whole = drawn(&change);
    let in_sight = InSight {
        scrolled: row_of(&whole, 14) as f32 * LINE,
        height: 4. * LINE,
    };

    command(&mut change, ChangeCommand::ToggleWhole);

    let now = files(&change).scrolled_from(&whole, in_sight, LINE);
    assert_eq!(height_of(&change, 11, now), 0.);
}

#[test]
fn a_text_that_was_binary_does_not_open_and_says_why() {
    let binary = "\
diff --git a/notes.txt b/notes.txt
index 1111111..2222222 100644
Binary files a/notes.txt and b/notes.txt differ
";
    let mut change = showing_what_does(binary, DiffScope::OneFile, DiffStyle::Unified);
    command(&mut change, ChangeCommand::ToggleWhole);

    let said = toast(answers(&mut change, "1111", Ok(text())));

    assert_eq!(said.tone, ToastTone::Warning);
    assert!(said.reason.contains("was binary"), "{}", said.reason);
    assert_eq!(extent(&change), Extent::Changes);
}

#[test]
fn a_selection_over_two_hunks_ends_when_the_file_opens() {
    for scope in [DiffScope::OneFile, DiffScope::AllFiles] {
        let mut change = showing(scope, DiffStyle::Unified);
        command(&mut change, ChangeCommand::SelectAll);
        assert!(files(&change).selection.is_some());

        open_by(&mut change, ChangeCommand::ToggleWhole);

        assert_eq!(files(&change).selection, None, "{scope:?}");
        assert_eq!(command(&mut change, ChangeCommand::Copy), []);
    }
}

#[test]
fn a_file_that_i_opened_long_ago_is_read_again_when_i_come_back() {
    let on = |branch: usize| ChangeRef {
        branch: format!("feature/{branch}"),
        ..change_of()
    };
    let show = |change: &mut ChangeState, branch: usize| {
        change.handle(ChangeInput::Show {
            subject: Subject::one(RowId::new(format!("worktree:/work/{branch}")), on(branch)),
            by: SelectedBy::Me,
        })
    };
    let reads = |change: &mut ChangeState, branch: usize| {
        change.handle(ChangeInput::FileRead {
            change: on(branch),
            head: "1111".to_owned(),
            path: FilePath::new(NOTES),
            read: Ok(text()),
        });
    };
    let is_asked = |events: &[ChangeEvent]| {
        let asks = |event: &ChangeEvent| matches!(event, ChangeEvent::WholeFileAsked { .. });
        events.iter().any(asks)
    };
    let mut change = one_file();
    for branch in 0..18 {
        show(&mut change, branch);
        change.handle(ChangeInput::Content {
            change: on(branch),
            message: Box::new(message(PATCH, "1111")),
        });
        go_to(&mut change, NOTES);
        command(&mut change, ChangeCommand::ToggleWhole);
        reads(&mut change, branch);
        assert_eq!(extent(&change), Extent::Whole);
    }

    let events = show(&mut change, 16);
    assert!(!is_asked(&events), "it is still there");
    go_to(&mut change, NOTES);
    assert_eq!(extent(&change), Extent::Whole);

    let events = show(&mut change, 0);
    assert!(is_asked(&events), "{events:?}");
    go_to(&mut change, NOTES);
    assert_eq!(extent(&change), Extent::Changes, "its text is on its way");
    reads(&mut change, 0);
    assert_eq!(extent(&change), Extent::Whole);
}

#[test]
fn a_file_that_no_daemon_reads_again_says_nothing_and_is_read_once_one_is_back() {
    let on = |branch: usize| ChangeRef {
        branch: format!("feature/{branch}"),
        ..change_of()
    };
    let show = |change: &mut ChangeState, branch: usize| {
        change.handle(ChangeInput::Show {
            subject: Subject::one(RowId::new(format!("worktree:/work/{branch}")), on(branch)),
            by: SelectedBy::Me,
        })
    };
    let says = |change: &mut ChangeState, branch: usize| {
        change.handle(ChangeInput::Content {
            change: on(branch),
            message: Box::new(message(PATCH, "1111")),
        })
    };
    let reads = |change: &mut ChangeState, branch: usize, read| {
        change.handle(ChangeInput::FileRead {
            change: on(branch),
            head: "1111".to_owned(),
            path: FilePath::new(NOTES),
            read,
        })
    };
    let asks = |events: &[ChangeEvent]| {
        let asks = |event: &&ChangeEvent| matches!(event, ChangeEvent::WholeFileAsked { .. });
        events.iter().filter(asks).count()
    };
    let mut change = one_file();
    for branch in 0..18 {
        show(&mut change, branch);
        says(&mut change, branch);
        go_to(&mut change, NOTES);
        command(&mut change, ChangeCommand::ToggleWhole);
        reads(&mut change, branch, Ok(text()));
    }
    assert_eq!(asks(&show(&mut change, 0)), 1);

    let reason = "no daemon answers".to_owned();
    let events = reads(&mut change, 0, Err(NotRead::NotAnswered { reason }));
    assert_eq!(events, [], "I asked for nothing");
    assert_eq!(
        asks(&show(&mut change, 0)),
        0,
        "it is not asked over and over"
    );

    assert_eq!(asks(&says(&mut change, 0)), 1);
    reads(&mut change, 0, Ok(text()));
    go_to(&mut change, NOTES);
    assert_eq!(extent(&change), Extent::Whole);
}

#[test]
fn a_replaced_line_at_the_top_stays_there_in_two_columns() {
    // Two columns have one row less above it, as they show the hunk before in one row less.
    let patch = PATCH.replace(
        "@@ -9,3 +9,3 @@\n",
        "@@ -3,2 +3,2 @@\n line 3\n-line four\n+line 4\n@@ -9,3 +9,3 @@\n",
    );
    assert_ne!(patch, PATCH);
    let mut change = showing_what_does(&patch, DiffScope::OneFile, DiffStyle::Unified);
    let diff = drawn(&change);
    // The removed line stands above the one that replaced it.
    let start = (row_of(&diff, 10) - 1) as f32 * LINE;

    let style = DiffStyle::Split;
    command(&mut change, ChangeCommand::LayOut { style });

    let now = scrolled(&change, &diff, start);
    assert_eq!(now, start - LINE);
    assert_eq!(height_of(&change, 10, now), 0.);
}

#[test]
fn a_push_that_closes_a_file_ends_what_i_selected_of_it() {
    for scope in [DiffScope::OneFile, DiffScope::AllFiles] {
        let mut change = showing(scope, DiffStyle::Unified);
        open_by(&mut change, ChangeCommand::ToggleWhole);
        let text = "line 20".to_owned();
        assert_eq!(
            copy_line(&mut change, NOTES, 20),
            [ChangeEvent::Copied { text }]
        );

        says(&mut change, message(PATCH, "2222"));

        assert_eq!(files(&change).selection, None, "{scope:?}");
        assert_eq!(command(&mut change, ChangeCommand::Copy), []);
    }
}

#[test]
fn a_push_that_closes_a_file_and_moves_its_lines_stays_at_the_line_and_not_at_its_number() {
    for scope in [DiffScope::OneFile, DiffScope::AllFiles] {
        let mut change = showing(scope, DiffStyle::Unified);
        open_by(&mut change, ChangeCommand::ToggleWhole);
        let whole = drawn(&change);
        let hidden = match scope {
            DiffScope::OneFile => 0,
            DiffScope::AllFiles => HEAD_ROWS,
        } as f32
            * LINE;
        let start = row_of(&whole, 30) as f32 * LINE - hidden;

        says(&mut change, message(&with_two_lines_above(), "2222"));

        // Line 32 was in sight too, and is another line now.
        let now = scrolled(&change, &whole, start);
        assert_eq!(height_of(&change, 32, now), hidden, "{scope:?}");
    }
}

#[test]
fn a_file_that_opens_while_i_am_at_another_one_leaves_my_selection() {
    let mut change = one_file();
    command(&mut change, ChangeCommand::ToggleWhole);
    go_to(&mut change, MADE);
    command(&mut change, ChangeCommand::SelectAll);
    let copied = command(&mut change, ChangeCommand::Copy);
    assert!(matches!(copied[..], [ChangeEvent::Copied { .. }]));

    answers(&mut change, "1111", Ok(text()));

    assert_eq!(command(&mut change, ChangeCommand::Copy), copied);
}
