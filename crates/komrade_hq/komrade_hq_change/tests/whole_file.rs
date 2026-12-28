//! Opening a file of a change whole, and going back to its diff.

use komrade_control_api::StreamMessage;
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeOptions, ChangeState, ChangeView,
    Code, CodePoint, DiffScope, DiffStyle, Extent, FilesView, Fold, HEAD_ROWS, InSight, NotRead,
    Press, Side, Subject, fixtures,
};
use komrade_hq_shell::{ChangeRef, FilePath, Focus, RowId, SelectedBy, Toast, ToastTone};
use komrade_review_api::{ChangeFiles, FileAtHead, FileText, ReadFileError};

const NOTES: &str = "notes.txt";
const MADE: &str = "made.txt";
const GONE: &str = "gone.txt";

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
    let mut fixture = fixtures::changes().remove(0);
    let StreamMessage::Snapshot(snapshot) = &mut fixture.message else {
        panic!("the fixture starts with a snapshot");
    };
    let ChangeFiles::Ready(at) = &mut snapshot.state.files else {
        panic!("the fixture has files");
    };
    at.head = head.to_owned();
    at.files.truncate(1);
    at.files[0].patch = patch.to_owned();
    fixture.message
}

/// A window that shows `scope` in `style`, at `notes.txt`.
fn showing(scope: DiffScope, style: DiffStyle) -> ChangeState {
    let mut change = ChangeState::with_options(ChangeOptions {
        scope,
        ..ChangeOptions::default()
    });
    change.handle(ChangeInput::Show {
        subject: Subject::one(RowId::new("worktree:/work/notes"), change_of()),
        by: SelectedBy::Me,
    });
    says(&mut change, message(PATCH, "1111"));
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
    change.handle(ChangeInput::FileRead {
        change: change_of(),
        head: head.to_owned(),
        path: FilePath::new(NOTES),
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
            let is_it = head.path_in_repository.as_str() == NOTES;
            let first = whole.first_row(file).filter(|_| is_it)?;
            Some(first + HEAD_ROWS + place(&whole.lay_out(file)?)?)
        }),
    };
    row.expect("the code shows the line")
}

/// How far the code is scrolled down after its last layout, when it was `scrolled` before.
fn scrolled(change: &ChangeState, scrolled: f32) -> f32 {
    let files = files(change);
    let stays = files.stays.as_ref().expect("a line stays where it is");
    let in_sight = InSight {
        scrolled,
        height: 30. * LINE,
    };
    stays.scrolled(&files.code, in_sight, LINE)
}

/// How far the line `number` is under the top of the code.
fn height_of(change: &ChangeState, number: u32, scrolled: f32) -> f32 {
    row_of(&files(change).code, number) as f32 * LINE - scrolled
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

            open_by(&mut change, ChangeCommand::ToggleWholeAt { row });

            let now = scrolled(&change, 0.);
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

        open_by(&mut change, ChangeCommand::ToggleWhole);
        let opened = scrolled(&change, start);
        assert_eq!(height_of(&change, 9, opened), before, "{scope:?}");

        command(&mut change, ChangeCommand::ToggleWhole);
        assert_eq!(scrolled(&change, opened), start, "{scope:?}");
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
