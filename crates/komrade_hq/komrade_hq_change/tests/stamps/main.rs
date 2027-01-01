//! Stamps and words of mine on the code, driven as the app drives the state, with a made-up review that answers.

mod answers;
mod finishing;
mod list;
mod undoing;

use std::hash::{DefaultHasher, Hash, Hasher};

use komrade_control_api::StreamMessage;
use komrade_hq_change::fixtures::{self, Desk};
use komrade_hq_change::ring::{Opens, RingInput, Way, WindowPoint};
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeOptions, ChangeState, ChangeView,
    CodePoint, DiffScope, DiffStyle, FilesView, ListCommand, NotWritten, Operation, Press, RingOn,
    Side, Subject, Write,
};
use komrade_hq_shell::{
    Attention, ChangeRef, FilePath, Focus, History, RowId, SelectedBy, Toast, ToastButton,
    ToastTone,
};
use komrade_review_api::{
    AddComment, ChangeFiles, CodeLines, Columns, DraftError, Given, NamedThread, OnThePlace, Place,
    Says, Sits, Span, StampKind, Stands, Thread, ThreadNow, Threads, Timestamp, Words, WrittenText,
};

use komrade_review_diff::{self as review, Anchor, FileSides, Patch, Sided};

const PATH: &str = "src/greeting.rs";

/// What `button` copies.
fn copies(button: &ToastButton) -> &str {
    match button {
        ToastButton::Copies(button) => &button.copies,
        ToastButton::Shows { .. } => panic!("it copies, and is not {button:?}"),
    }
}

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

fn change_of() -> ChangeRef {
    ChangeRef {
        repository: "example.com/acme/widgets".parse().expect("a repository"),
        branch: "feature/greeting".to_owned(),
    }
}

/// The first message of the stream of a change whose one file has the diff `patch`, with `threads` on it.
fn message(patch: &str, threads: &[ThreadNow]) -> ChangeMessage {
    let mut fixture = fixtures::changes().remove(0);
    let StreamMessage::Snapshot(snapshot) = &mut fixture.message else {
        panic!("the fixture starts with a snapshot");
    };
    let ChangeFiles::Ready(at) = &mut snapshot.state.files else {
        panic!("the fixture has files");
    };
    at.files.truncate(1);
    at.files[0].path = PATH.to_owned();
    at.files[0].patch = patch.to_owned();
    // Another diff is one of another head.
    let mut hasher = DefaultHasher::new();
    patch.hash(&mut hasher);
    at.head = format!("{:0>40x}", hasher.finish());
    snapshot.state.threads = Threads::Ready {
        threads: threads.to_vec(),
    };
    fixture.message
}

/// Changes with the greeting in front, and the review that answers it.
struct Desktop {
    change: ChangeState,
    desk: Desk,
    history: History<Operation>,
}

impl Desktop {
    fn over(style: DiffStyle, patch: &str) -> Self {
        let mut change = ChangeState::with_options(ChangeOptions {
            scope: DiffScope::OneFile,
            ..ChangeOptions::default()
        });
        change.handle(ChangeInput::Show {
            subject: Subject::one(RowId::new("worktree:/work/greeting"), change_of()),
            by: SelectedBy::Me,
        });
        let mut this = Self {
            change,
            desk: Desk::default(),
            history: History::default(),
        };
        this.arrives(message(patch, &[]));
        this.run(ChangeCommand::LayOut { style });
        this
    }

    fn in_one_column() -> Self {
        Self::over(DiffStyle::Unified, GREETING)
    }

    fn arrives(&mut self, message: ChangeMessage) {
        self.change.handle(ChangeInput::Content {
            change: change_of(),
            message: Box::new(message),
        });
    }

    /// Runs `command`, and answers nothing.
    fn run(&mut self, command: ChangeCommand) -> Vec<ChangeEvent> {
        self.takes(ChangeInput::Command(command))
    }

    /// Takes in `input`, and returns what happened but for what the history hears, as it does in the app.
    fn takes(&mut self, input: ChangeInput) -> Vec<ChangeEvent> {
        let mut others = Vec::new();
        for event in self.change.handle(input) {
            match event {
                ChangeEvent::Step(news) => news.tell(&mut self.history),
                other => others.push(other),
            }
        }
        others
    }

    /// Runs what `key` does, and answers whatever review is asked for.
    fn key(&mut self, key: &str) -> Vec<ChangeEvent> {
        let focus = match self.files().words {
            Some(_) => Focus::TextInPlace,
            None => Focus::Tab,
        };
        let command = self.change.first_command_for(key, focus);
        let command = command.unwrap_or_else(|| panic!("`{key}` is a letter of the stamps"));
        let events = self.run(command);
        self.answered(events)
    }

    /// Answers what `events` ask of review, until they ask nothing.
    fn answered(&mut self, events: Vec<ChangeEvent>) -> Vec<ChangeEvent> {
        let mut said = Vec::new();
        let mut events = events;
        while !events.is_empty() {
            let mut next = Vec::new();
            for event in events {
                if let ChangeEvent::WriteAsked(write) = &event {
                    let answer = self.desk.write(write.clone(), Timestamp::UNIX_EPOCH);
                    if let Write::Restore(_) = write {
                        let message = self.desk.threads_on(&change_of());
                        self.arrives(message);
                    }
                    next.extend(self.takes(ChangeInput::Written(answer)));
                }
                said.push(event);
            }
            events = next;
        }
        said
    }

    fn selects(&mut self, from: CodePoint, to: CodePoint) {
        let press = Press::Place;
        self.run(ChangeCommand::Press { at: from, press });
        self.run(ChangeCommand::Drag { to });
        self.run(ChangeCommand::Release);
    }

    fn clicks(&mut self, at: CodePoint) {
        let press = Press::Place;
        self.run(ChangeCommand::Press { at, press });
        self.run(ChangeCommand::Release);
    }

    fn files(&self) -> &FilesView {
        match self.change.view() {
            ChangeView::Files(files) => files,
            other => panic!("the files, and not {other:?}"),
        }
    }

    /// The stamps on the code, by their number, each with its words.
    fn stamps(&self) -> Vec<(u32, Option<StampKind>, Option<&str>)> {
        let stamps = self.files().stamps.iter();
        stamps
            .map(|it| {
                (
                    it.number,
                    it.kind,
                    it.words.as_ref().map(WrittenText::as_str),
                )
            })
            .collect()
    }

    fn types(&mut self, words: &str) {
        let words = WrittenText::new(words);
        self.run(ChangeCommand::WordsTyped { words });
    }
}

const fn at(row: usize, side: Side, column: usize) -> CodePoint {
    CodePoint { row, side, column }
}

const fn unified(row: usize, column: usize) -> CodePoint {
    at(row, Side::Unified, column)
}

const fn lines(start: u32, count: u32) -> Span {
    Span {
        start,
        count,
        columns: None,
    }
}

const fn part(start: u32, count: u32, first: u32, last: u32) -> Span {
    Span {
        start,
        count,
        columns: Some(Columns { first, last }),
    }
}

fn new(span: Span) -> Place {
    Place {
        old: None,
        new: Some(span),
    }
}

fn old(span: Span) -> Place {
    Place {
        old: Some(span),
        new: None,
    }
}

fn both(old: Span, new: Span) -> Place {
    Place {
        old: Some(old),
        new: Some(new),
    }
}

/// What review was asked for in `events`.
fn asked(events: &[ChangeEvent]) -> Vec<&Write> {
    let writes = events.iter().filter_map(|event| match event {
        ChangeEvent::WriteAsked(write) => Some(write),
        _ => None,
    });
    writes.collect()
}

fn said(events: &[ChangeEvent]) -> Option<&Toast> {
    events.iter().find_map(|event| match event {
        ChangeEvent::Say(toast) => Some(toast),
        _ => None,
    })
}

/// Where the one comment that `events` add is.
fn added_at(events: &[ChangeEvent]) -> Option<Place> {
    match asked(events)[..] {
        [Write::Add(AddComment { place, .. })] => Some(place.clone()),
        _ => None,
    }
}

/// The thread `number` with `kind` on `place`, which stands as `stands`.
fn thread(number: u32, kind: StampKind, place: Place, stands: Stands) -> ThreadNow {
    let mut desk = Desk::default();
    let add = Write::Add(AddComment {
        repository: change_of().repository,
        branch: change_of().branch,
        head: "1".repeat(40),
        path: PATH.to_owned(),
        place: place.clone(),
        says: Says {
            stamp: Some(kind),
            words: None,
            suggestion: None,
        },
        saw: OnThePlace::Nothing,
    });
    let wrote = desk.write(add, Timestamp::UNIX_EPOCH).expect("it is added");
    let komrade_hq_change::Wrote::Changed(changed) = wrote else {
        panic!("a comment is there now");
    };
    let mut thread: Thread = changed.thread;
    thread.id = number;
    thread.comment.number = number;
    thread.stands = stands;
    ThreadNow {
        thread,
        sits: Sits::At {
            path: PATH.to_owned(),
            place,
        },
    }
}

#[test]
fn a_click_marks_its_line_and_the_letters_are_the_stamps_until_the_mark_ends() {
    let mut hq = Desktop::in_one_column();
    assert!(!hq.change.has_the_letters());
    assert_eq!(hq.change.first_command_for("w", Focus::Tab), None);

    hq.clicks(unified(3, 7));
    assert!(hq.files().selection.is_some_and(|it| it.is_empty()));
    let why = ChangeCommand::Stamp {
        kind: StampKind::Why,
    };
    assert_eq!(hq.change.first_command_for("w", Focus::Tab), Some(why));
    for elsewhere in [Focus::Commands, Focus::Text, Focus::Session, Focus::Menu] {
        assert_eq!(hq.change.first_command_for("w", elsewhere), None);
    }
    for of_the_table in ["v", "j", "cmd-c", "x"] {
        assert_eq!(hq.change.first_command_for(of_the_table, Focus::Tab), None);
    }

    assert_eq!(hq.run(ChangeCommand::Copy), []);
    let event = hq.key("escape");
    assert_eq!(event, []);
    assert_eq!(hq.files().selection, None);
    assert!(!hq.change.has_the_letters());
}

#[test]
fn a_stamp_is_on_exactly_what_i_selected_and_on_the_line_of_a_mark() {
    let one = DiffStyle::Unified;
    let two = DiffStyle::Split;
    let (left, right) = (Side::Old, Side::New);
    let end = usize::MAX;
    let cases = [
        (
            "a mark",
            one,
            unified(3, 7),
            unified(3, 7),
            new(lines(5, 1)),
        ),
        (
            "a removed line",
            one,
            unified(2, 0),
            unified(2, 0),
            old(lines(5, 1)),
        ),
        (
            "a word",
            one,
            unified(3, 8),
            unified(3, 16),
            new(part(5, 1, 9, 16)),
        ),
        (
            "a word and blanks",
            one,
            unified(3, 7),
            unified(3, 17),
            new(part(5, 1, 9, 16)),
        ),
        (
            "its whole text",
            one,
            unified(3, 4),
            unified(3, end),
            new(lines(5, 1)),
        ),
        (
            "more than it",
            one,
            unified(3, 0),
            unified(4, 2),
            new(lines(5, 1)),
        ),
        (
            "lines",
            one,
            unified(3, 0),
            unified(5, end),
            new(lines(5, 3)),
        ),
        (
            "from the middle of one to that of another",
            one,
            unified(3, 8),
            unified(4, 11),
            new(part(5, 2, 9, 11)),
        ),
        (
            "removed and added ones",
            one,
            unified(2, 0),
            unified(4, end),
            both(lines(5, 1), lines(5, 2)),
        ),
        (
            "with one that stays",
            one,
            unified(1, 0),
            unified(4, end),
            both(lines(5, 1), lines(4, 3)),
        ),
        (
            "the new side",
            two,
            at(2, right, 0),
            at(3, right, end),
            new(lines(5, 2)),
        ),
        (
            "the old side",
            two,
            at(2, left, 0),
            at(2, left, end),
            old(lines(5, 1)),
        ),
        (
            "the old side of one that stays",
            two,
            at(1, left, 3),
            at(1, left, 3),
            new(lines(4, 1)),
        ),
        (
            "the old side over both",
            two,
            at(1, left, 0),
            at(2, left, end),
            old(lines(4, 2)),
        ),
    ];
    for (what, style, from, to, place) in cases {
        let mut hq = Desktop::over(style, GREETING);
        hq.selects(from, to);
        let events = hq.key("r");
        assert_eq!(added_at(&events), Some(place), "{what}");
        assert!(hq.files().selection.is_some(), "{what}: it stays");
        assert_eq!(hq.stamps(), [(1, Some(StampKind::Rename), None)], "{what}");
    }
}

/// The whole file that [`GREETING`] is of, at the base and at the head.
fn whole_greeting() -> (String, String) {
    let around = |from: usize, to: usize| (from..to).map(|line| format!("// {line}\n")).collect();
    let (head, between): (String, String) = (around(1, 4), around(7, 20));
    let old = "    let name = \"world\";\n    format!(\"hello {name}\")\n }\n";
    let new = "    let name = \"world\";\n    let greeting = \"good morning\";\n    format!(\"{greeting} {name}\")\n }\n";
    let old = old.replace("\n }", "\n}");
    let new = new.replace("\n }", "\n}");
    (
        format!("{head}{old}{between}    bye()\n"),
        format!("{head}{new}{between}    goodbye()\n"),
    )
}

#[test]
fn a_stamp_is_asked_for_where_review_says_that_it_is() {
    let (old_text, new_text) = whole_greeting();
    let patch = Patch::parse(GREETING).expect("a patch");
    let file = &patch.files()[0];
    let in_the_diff = |span: Span| review::Span {
        lines: review::LineRange {
            start: span.start,
            count: span.count,
        },
        columns: span.columns.map(|it| review::Columns {
            first: it.first,
            last: it.last,
        }),
    };
    let on_the_wire = |span: review::Span| Span {
        start: span.lines.start,
        count: span.lines.count,
        columns: span.columns.map(|it| Columns {
            first: it.first,
            last: it.last,
        }),
    };
    let anchored = |place: &Place| {
        let place = match (place.old, place.new) {
            (Some(old), None) => Sided::Old(in_the_diff(old)),
            (None, Some(new)) => Sided::New(in_the_diff(new)),
            (Some(old), Some(new)) => Sided::Both {
                old: in_the_diff(old),
                new: in_the_diff(new),
            },
            (None, None) => panic!("a stamp is on some side"),
        };
        let texts = FileSides {
            old: Some(old_text.as_str()),
            new: Some(new_text.as_str()),
        };
        let anchor = Anchor::new(file, place, texts).expect("it is in the file");
        match anchor.place() {
            Sided::Old(span) => old(on_the_wire(span)),
            Sided::New(span) => new(on_the_wire(span)),
            Sided::Both { old, new } => both(on_the_wire(old), on_the_wire(new)),
        }
    };

    let columns = [0, 3, 4, 8, 16, 17, usize::MAX];
    let mut compared = 0;
    for (style, side, last_row) in [
        (DiffStyle::Unified, Side::Unified, 5),
        (DiffStyle::Split, Side::Old, 4),
        (DiffStyle::Split, Side::New, 4),
    ] {
        let mut hq = Desktop::over(style, GREETING);
        let points = (1..=last_row).flat_map(|row| columns.map(|column| at(row, side, column)));
        let points: Vec<CodePoint> = points.collect();
        for (first, from) in points.iter().enumerate() {
            for to in &points[first..] {
                hq.selects(*from, *to);
                let kind = StampKind::Bad;
                let events = hq.run(ChangeCommand::Stamp { kind });
                let Some(place) = added_at(&events) else {
                    continue;
                };
                assert_eq!(anchored(&place), place, "{from:?} to {to:?}");
                compared += 1;
                let refused = Err(NotWritten::Refused(DraftError::NotSaved));
                hq.change.handle(ChangeInput::Written(refused));
            }
        }
    }
    assert!(compared > 1_000, "only {compared} of them were compared");
}

/// The place and the path of the one comment that `events` add.
fn added_in(events: &[ChangeEvent]) -> Option<(String, Place)> {
    match asked(events)[..] {
        [Write::Add(add)] => Some((add.path.clone(), add.place.clone())),
        _ => None,
    }
}

const OTHER: &str = "src/other.rs";

/// The greeting and another file, with a stamp on the lines 5 and 21 of the first.
fn two_files() -> ChangeMessage {
    let bad = |number, line| thread(number, StampKind::Bad, new(lines(line, 1)), Stands::NotSent);
    let mut message = message(GREETING, &[bad(1, 5), bad(2, 21)]);
    let StreamMessage::Snapshot(snapshot) = &mut message else {
        panic!("it is a snapshot");
    };
    let ChangeFiles::Ready(at) = &mut snapshot.state.files else {
        panic!("it has files");
    };
    // The files of a head that is held already are not read again.
    at.head = "2".repeat(40);
    let mut other = at.files[0].clone();
    other.path = OTHER.to_owned();
    let patch = GREETING.replace(PATH, OTHER);
    other.patch = patch
        .replace("@@ -4,3 +4,4 @@", "@@ -64,3 +64,4 @@")
        .replace("@@ -20 +21 @@", "@@ -80 +81 @@");
    at.files.push(other);
    message
}

fn choose(number: u32) -> ChangeCommand {
    ChangeCommand::ChooseStamp {
        change: change_of(),
        number,
    }
}

#[test]
fn a_stamp_that_i_clicked_does_not_take_the_next_one_to_its_line_in_another_file() {
    let mut hq = Desktop::in_one_column();
    hq.arrives(two_files());
    hq.run(choose(1));
    let row = hq.files().selection.expect("a mark").rows().start;
    hq.run(ChangeCommand::SelectFile {
        path: FilePath::new(OTHER),
    });
    hq.clicks(unified(row, 0));
    let events = hq.run(ChangeCommand::TakeOff);
    assert_eq!(asked(&events), Vec::<&Write>::new());
    let events = hq.key("t");
    let there = (OTHER.to_owned(), new(lines(65, 1)));
    assert_eq!(added_in(&events), Some(there));
}

#[test]
fn nor_to_the_line_that_has_its_row_after_a_fold() {
    let mut hq = Desktop::in_one_column();
    hq.run(ChangeCommand::ToggleScope);
    hq.arrives(two_files());
    let clicked = |hq: &mut Desktop, row| {
        hq.clicks(unified(row, 0));
        added_in(&hq.key("t"))
    };
    hq.run(choose(2));
    let row = hq.files().selection.expect("a mark").rows().start;
    hq.run(ChangeCommand::ToggleFoldOf {
        path: FilePath::new(PATH),
    });
    let (path, _) = clicked(&mut hq, row).expect("a line has this row now");
    assert_eq!(path, OTHER);
}

#[test]
fn nor_to_its_old_number_after_a_rebase() {
    let mut hq = Desktop::in_one_column();
    let stamp = thread(1, StampKind::Bad, new(lines(5, 1)), Stands::NotSent);
    hq.arrives(message(GREETING, &[stamp]));
    hq.run(choose(1));
    let before = hq.files().selection;
    hq.key("c");
    let moved = GREETING.replace("@@ -4,3 +4,4 @@", "@@ -4,3 +6,4 @@");
    hq.arrives(message(&moved, &[]));
    assert_eq!(hq.files().selection, before, "its row is the same");
    hq.types("Too long.");
    let events = hq.key("enter");
    assert_eq!(added_at(&events), Some(new(lines(7, 1))), "my words");
    let events = hq.key("t");
    assert_eq!(added_at(&events), Some(new(lines(7, 1))), "a stamp");
}

#[test]
fn no_words_are_lost_when_what_stands_there_was_sent_while_i_wrote() {
    let line = new(lines(5, 1));
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    hq.key("c");
    hq.types("Too long.");
    let on_its_way = thread(1, StampKind::Bad, line, Stands::OnItsWay);
    hq.arrives(message(GREETING, &[on_its_way]));
    let events = hq.key("enter");
    let toast = said(&events).expect("I am told");
    assert!(toast.title.contains("on its way"));
    let button = toast.button.as_ref().expect("a button");
    assert_eq!(copies(button), "Too long.");
    assert_eq!(
        toast.tone,
        ToastTone::Failed,
        "nobody else has them, so it stays"
    );
}

#[test]
fn an_open_field_stays_as_it_is_when_the_palette_opens_one() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    hq.key("c");
    hq.types("Too long.");
    let before = hq.files().words.clone();
    assert_eq!(hq.run(ChangeCommand::WriteWords), []);
    assert_eq!(hq.files().words, before);
}

#[test]
fn the_overview_keeps_the_words_and_no_letter_sets_a_stamp_under_it() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    hq.key("c");
    hq.types("Too long.");
    let selection = hq.files().selection;

    let events = hq.run(ChangeCommand::ToggleOverview);
    assert!(
        events.contains(&ChangeEvent::FieldLeft) && events.contains(&ChangeEvent::OverviewOpened)
    );
    let asked = |it: &ChangeEvent| matches!(it, ChangeEvent::WriteAsked(_));
    assert!(events.iter().any(asked), "my words are kept: {events:?}");
    hq.answered(events);
    assert!(!hq.change.has_the_letters());
    assert_eq!(hq.change.first_command_for("b", Focus::Tab), None);

    hq.run(ChangeCommand::ToggleOverview);
    assert_eq!(hq.files().selection, selection);
    assert!(hq.change.has_the_letters());
}

#[test]
fn what_waits_to_go_from_a_place_does_not_take_another_stamp_there_after_a_push() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    let bad = ChangeCommand::Stamp {
        kind: StampKind::Bad,
    };
    let events = hq.run(bad);
    hq.run(ChangeCommand::TakeOff);
    let moved = GREETING.replace("@@ -4,3 +4,4 @@", "@@ -4,3 +6,4 @@");
    let another = thread(9, StampKind::Test, new(lines(5, 1)), Stands::NotSent);
    hq.arrives(message(&moved, &[another]));
    let events = hq.answered(events);
    assert!(matches!(asked(&events)[..], [Write::Add(_)]));
    assert!(said(&events).is_some_and(|toast| toast.reason.contains("another head")));
}

#[test]
fn u_says_so_when_the_stamp_of_a_line_is_on_a_part_of_it() {
    let mut hq = Desktop::in_one_column();
    let on_a_part = thread(1, StampKind::Bad, new(part(5, 1, 9, 16)), Stands::NotSent);
    hq.arrives(message(GREETING, &[on_a_part]));
    hq.clicks(unified(3, 0));
    let events = hq.key("u");
    assert_eq!(asked(&events), Vec::<&Write>::new());
    assert!(said(&events).is_some_and(|toast| toast.title.contains("taken off")));
}

#[test]
fn nothing_is_set_on_two_hunks_or_on_what_is_no_code_and_i_am_told() {
    let mut hq = Desktop::in_one_column();
    hq.selects(unified(4, 0), unified(8, 5));
    let events = hq.key("b");
    assert_eq!(asked(&events), Vec::<&Write>::new());
    assert!(said(&events).is_some_and(|toast| toast.reason.contains("whole file")));

    hq.selects(unified(3, 0), unified(3, 3));
    let events = hq.key("b");
    assert_eq!(
        asked(&events),
        Vec::<&Write>::new(),
        "it holds blanks alone"
    );
    assert!(said(&events).is_some());
}

#[test]
fn a_letter_waits_for_the_answer_to_the_one_before_it() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    let stamp = |kind| ChangeCommand::Stamp { kind };
    let first = hq.run(stamp(StampKind::Bad));
    assert_eq!(asked(&first).len(), 1);
    assert_eq!(hq.run(stamp(StampKind::Test)), []);
    assert_eq!(hq.run(ChangeCommand::TakeOff), []);

    let events = hq.answered(first);
    let asked = asked(&events);
    let [Write::Add(_), Write::Add(_), Write::Delete(delete)] = asked[..] else {
        panic!("one after the other, and not {asked:?}");
    };
    assert_eq!(
        delete.comment, 2,
        "the one that took the place of the first"
    );
    assert_eq!(hq.stamps(), []);
}

#[test]
fn an_older_answer_never_replaces_what_the_stream_said_later() {
    let line = new(lines(5, 1));
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    let bad = ChangeCommand::Stamp {
        kind: StampKind::Bad,
    };
    let events = hq.run(bad);
    let [Write::Add(add)] = asked(&events)[..] else {
        panic!("it is asked for");
    };
    let answer = hq
        .desk
        .write(Write::Add(add.clone()), Timestamp::UNIX_EPOCH);

    // Another window set another one on it before the answer was here.
    let later = thread(2, StampKind::Test, line, Stands::NotSent);
    hq.arrives(message(GREETING, &[later]));
    hq.change.handle(ChangeInput::Written(answer));
    assert_eq!(hq.stamps(), [(2, Some(StampKind::Test), None)]);
}

#[test]
fn what_i_do_next_counts_on_the_answer_when_the_stream_said_something_older_meanwhile() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    let bad = ChangeCommand::Stamp {
        kind: StampKind::Bad,
    };
    let events = hq.run(bad);
    let elsewhere = thread(7, StampKind::Test, new(lines(7, 1)), Stands::NotSent);
    hq.arrives(message(GREETING, std::slice::from_ref(&elsewhere)));
    hq.run(ChangeCommand::TakeOff);

    let events = hq.answered(events);
    assert!(
        matches!(asked(&events)[..], [Write::Add(_), Write::Delete(it)] if it.comment == 1),
        "the stamp that the stream did not say yet goes"
    );
    assert_eq!(hq.stamps(), [(7, Some(StampKind::Test), None)]);
}

#[test]
fn another_stamp_takes_the_place_of_the_first_and_the_same_one_does_nothing() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(2, 0));
    hq.key("d");
    assert_eq!(hq.stamps(), [(1, Some(StampKind::PutBack), None)]);
    assert_eq!(hq.key("d"), [], "it is there");
    hq.key("w");
    assert_eq!(hq.stamps(), [(2, Some(StampKind::Why), None)]);
}

#[test]
fn u_takes_off_what_was_not_sent_resolves_what_was_and_leaves_what_is_on_its_way() {
    let line = |row: u32| new(lines(row, 1));
    let sent = Stands::Sent { message: None };
    let mut hq = Desktop::in_one_column();
    let threads = [
        thread(1, StampKind::Bad, line(4), Stands::NotSent),
        thread(2, StampKind::Bad, line(5), sent.clone()),
        thread(3, StampKind::Bad, line(6), Stands::OnItsWay),
        thread(4, StampKind::Test, line(7), sent),
        thread(5, StampKind::Why, line(7), Stands::NotSent),
    ];
    hq.arrives(message(GREETING, &threads));

    let mut u_at = |row| {
        hq.clicks(unified(row, 0));
        hq.run(ChangeCommand::TakeOff)
    };
    let events = u_at(1);
    assert!(matches!(asked(&events)[..], [Write::Delete(it)] if it.comment == 1));
    let refused = Err(NotWritten::Refused(DraftError::NotSaved));
    hq.change.handle(ChangeInput::Written(refused.clone()));

    let mut u_at = |row| {
        hq.clicks(unified(row, 0));
        let events = hq.run(ChangeCommand::TakeOff);
        if !asked(&events).is_empty() {
            hq.change.handle(ChangeInput::Written(refused.clone()));
        }
        events
    };
    let events = u_at(3);
    assert!(
        matches!(asked(&events)[..], [Write::Resolve(it)] if it.named == NamedThread::Thread(2))
    );
    let events = u_at(4);
    assert_eq!(asked(&events), Vec::<&Write>::new());
    assert!(said(&events).is_some_and(|toast| toast.title.contains("on its way")));
    let events = u_at(5);
    assert!(
        matches!(asked(&events)[..], [Write::Delete(it)] if it.comment == 5),
        "what was not sent goes first"
    );
    assert_eq!(u_at(8), [], "nothing is there");
}

#[test]
fn my_words_go_next_to_the_stamp_and_i_change_them_where_they_are() {
    let mut hq = Desktop::in_one_column();
    hq.selects(unified(3, 8), unified(3, 16));
    hq.key("r");

    let events = hq.key("c");
    assert_eq!(events, [ChangeEvent::FieldOpened]);
    let field = hq.files().words.clone().expect("the field");
    assert_eq!((field.words.as_str(), field.rows), ("", 3..4));
    for letter in ["r", "u", "backspace"] {
        let command = hq.change.first_command_for(letter, Focus::TextInPlace);
        assert_eq!(command, None, "{letter} is text");
    }
    hq.types("salutation ");
    let events = hq.key("enter");
    assert!(events.contains(&ChangeEvent::FieldLeft));
    let rename = Some(StampKind::Rename);
    assert_eq!(hq.stamps(), [(2, rename, Some("salutation"))]);
    assert_eq!(hq.files().words, None);

    hq.key("c");
    let field = hq.files().words.clone().expect("the field");
    assert_eq!(field.words.as_str(), "salutation");
    hq.types("something else");
    assert_eq!(hq.key("escape"), [ChangeEvent::FieldLeft]);
    assert_eq!(
        hq.stamps(),
        [(2, rename, Some("salutation"))],
        "as they were"
    );

    hq.key("c");
    hq.types("  ");
    let events = hq.key("enter");
    assert!(matches!(asked(&events)[..], [Write::Change(_)]));
    assert_eq!(hq.stamps(), [(2, rename, None)]);
}

#[test]
fn a_suggestion_stays_when_i_take_out_the_words_beside_it() {
    let mut there = thread(1, StampKind::Bad, new(lines(4, 1)), Stands::NotSent);
    let suggestion = Some(CodeLines(vec!["let a = 1;".to_owned()]));
    there.thread.comment.stamp = None;
    there.thread.comment.words = Some(Words {
        text: WrittenText::new("words"),
        given: Given::Typed,
    });
    there.thread.comment.suggestion = suggestion.clone();
    let mut hq = Desktop::in_one_column();
    hq.arrives(message(GREETING, &[there]));
    hq.clicks(unified(1, 0));
    hq.key("c");
    hq.types("");

    let events = hq.key("enter");
    let [Write::Change(change)] = asked(&events)[..] else {
        panic!("it is changed, and not deleted: {events:?}");
    };
    assert_eq!(change.says.suggestion, suggestion);
    assert_eq!(change.says.words, None);
}

#[test]
fn words_alone_go_when_nothing_is_left_of_them_and_the_same_ones_are_not_written_again() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(8, 0));
    hq.key("c");
    hq.types("Say when.");
    let events = hq.key("enter");
    let [Write::Add(add)] = asked(&events)[..] else {
        panic!("they are written");
    };
    let words = Words {
        text: WrittenText::new("Say when."),
        given: Given::Typed,
    };
    assert_eq!(add.says.words, Some(words));
    assert_eq!(hq.stamps(), [(1, None, Some("Say when."))]);

    hq.key("c");
    assert_eq!(hq.key("enter"), [ChangeEvent::FieldLeft]);
    hq.key("c");
    hq.types("");
    let events = hq.key("enter");
    assert!(matches!(asked(&events)[..], [Write::Delete(_)]));
    assert_eq!(hq.stamps(), []);
}

#[test]
fn my_words_are_kept_when_i_go_elsewhere_and_can_be_copied_when_review_does_not_take_them() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    hq.key("c");
    hq.types("Too long.");
    let press = Press::Place;
    let events = hq.run(ChangeCommand::Press {
        at: unified(8, 0),
        press,
    });
    assert!(events.contains(&ChangeEvent::FieldLeft));
    assert_eq!(
        added_at(&events),
        Some(new(lines(5, 1))),
        "where I wrote them"
    );

    let refused = Err(NotWritten::Refused(DraftError::NotSaved));
    let events = hq.change.handle(ChangeInput::Written(refused));
    let toast = said(&events).expect("I am told");
    let button = toast.button.as_ref().expect("a button");
    assert_eq!(copies(button), "Too long.");
    assert!(!format!("{events:?}").contains("Too long."));

    // What goes well after that leaves them there.
    let lost = toast.about.clone();
    hq.clicks(unified(8, 0));
    let events = hq.key("b");
    assert!(!events.contains(&ChangeEvent::Unsay(lost)));
}

#[test]
fn a_click_on_a_part_chooses_the_smallest_stamp_there_and_one_on_its_letter_what_it_is_on() {
    let on_the_call = new(part(6, 1, 5, 32));
    let on_the_name = new(part(6, 1, 15, 22));
    let on_both = both(lines(5, 1), lines(5, 2));
    let threads = [
        thread(1, StampKind::Bad, on_the_call, Stands::NotSent),
        thread(2, StampKind::Rename, on_the_name, Stands::NotSent),
        thread(3, StampKind::Overdone, on_both, Stands::NotSent),
        thread(4, StampKind::Keep, new(lines(4, 3)), Stands::NotSent),
    ];
    let mut hq = Desktop::in_one_column();
    hq.arrives(message(GREETING, &threads));

    let deleted_by_a_click_at = |hq: &mut Desktop, column| {
        hq.clicks(unified(4, column));
        let events = hq.run(ChangeCommand::TakeOff);
        let refused = Err(NotWritten::Refused(DraftError::NotSaved));
        let number = match asked(&events)[..] {
            [Write::Delete(it)] => Some(it.comment),
            _ => None,
        };
        if number.is_some() {
            hq.change.handle(ChangeInput::Written(refused));
        }
        number
    };
    assert_eq!(deleted_by_a_click_at(&mut hq, 16), Some(2));
    assert_eq!(deleted_by_a_click_at(&mut hq, 6), Some(1));
    assert_eq!(deleted_by_a_click_at(&mut hq, 0), None, "it marks the line");

    let choose = |number| ChangeCommand::ChooseStamp {
        change: change_of(),
        number,
    };
    hq.run(choose(3));
    let mark = hq.files().selection.expect("a mark");
    assert!(mark.is_empty());
    assert_eq!(mark.rows(), 2..3, "its first line");

    // The old line is between the new ones, and is no part of what this stamp is on.
    hq.run(choose(4));
    assert_eq!(hq.files().selection.map(|it| it.rows()), Some(1..5));
    let events = hq.run(ChangeCommand::TakeOff);
    assert!(matches!(asked(&events)[..], [Write::Delete(it)] if it.comment == 4));
}

#[test]
fn of_two_stamps_on_the_same_lines_the_one_that_was_not_sent_has_the_letter() {
    let there = || new(lines(5, 1));
    let sent = Stands::Sent { message: None };
    let threads = [
        thread(1, StampKind::Test, there(), sent),
        thread(2, StampKind::Why, there(), Stands::NotSent),
        thread(3, StampKind::Bad, new(part(5, 1, 1, 3)), Stands::NotSent),
    ];
    let mut hq = Desktop::in_one_column();
    hq.arrives(message(GREETING, &threads));
    let on_it = |stamps| komrade_hq_change::on_line(stamps, Side::New, 5, 80);
    let stamps = on_it(&hq.files().stamps[..]);
    let has_it = |stamps| komrade_hq_change::at_the_numbers(stamps).map(|it| it.stamp.number);
    assert_eq!(stamps.len(), 3);
    assert_eq!(has_it(&stamps[..]), Some(2));
    assert_eq!(has_it(&stamps[..1]), Some(1), "the one that is there");
    assert_eq!(has_it(&stamps[2..]), None, "a part has its mark under it");
}

#[test]
fn the_code_has_what_is_there_now_and_not_what_is_resolved_or_lost_its_place() {
    let line = |row: u32| new(lines(row, 1));
    let resolved = Stands::Resolved {
        by: komrade_review_api::ResolvedBy::Me,
        at: Timestamp::UNIX_EPOCH,
        message: None,
    };
    let lost = ThreadNow {
        sits: Sits::Outdated {
            path: PATH.to_owned(),
        },
        ..thread(3, StampKind::Bad, line(6), Stands::NotSent)
    };
    let threads = [
        thread(1, StampKind::Bad, line(4), Stands::NotSent),
        thread(2, StampKind::Bad, line(5), resolved),
        lost,
    ];
    let mut hq = Desktop::in_one_column();
    hq.arrives(message(GREETING, &threads));
    assert_eq!(hq.stamps(), [(1, Some(StampKind::Bad), None)]);
}

#[test]
fn what_i_selected_goes_along_with_its_lines_and_ends_when_it_is_not_certain_which_ones_they_are() {
    let twice = |patch: &str| {
        let first = patch.replace("@@ -4,3 +4,4 @@", "@@ -4,3 +4,5 @@");
        first.replace("+    let greeting", "+    // One more.\n+    let greeting")
    };
    let mut hq = Desktop::in_one_column();
    hq.selects(unified(3, 8), unified(3, 16));
    hq.arrives(message(&twice(GREETING), &[]));
    let selection = hq.files().selection.expect("its line is still there");
    assert_eq!(selection.rows(), 4..5);
    assert_eq!(added_at(&hq.key("r")), Some(new(part(6, 1, 9, 16))));

    // The line is another one now.
    let other = GREETING.replace("good morning", "good evening");
    hq.arrives(message(&other, &[]));
    assert_eq!(hq.files().selection, None);

    // The same line stands there twice, with other ones around both.
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(8, 0));
    let copies = GREETING.replace(
        "@@ -20 +21 @@ fn farewell() {\n-    bye()\n+    goodbye()\n",
        "@@ -20 +21,3 @@ fn farewell() {\n-    see_you()\n+    goodbye()\n+    wave()\n+    goodbye()\n",
    );
    hq.arrives(message(&copies, &[]));
    assert_eq!(hq.files().selection, None);
}

#[test]
fn my_words_stay_in_the_field_while_the_code_moves_and_are_written_where_it_is_now() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    hq.key("c");
    hq.types("Too long.");
    let moved = GREETING.replace("@@ -4,3 +4,4 @@", "@@ -4,3 +6,4 @@");
    hq.arrives(message(&moved, &[]));
    assert!(hq.files().words.is_some());
    let events = hq.key("enter");
    assert_eq!(added_at(&events), Some(new(lines(7, 1))));
}

#[test]
fn what_i_go_on_typing_after_a_push_closed_the_field_is_no_command() {
    let cut_off = |words| {
        let mut hq = Desktop::in_one_column();
        hq.clicks(unified(3, 0));
        hq.key("c");
        hq.types(words);
        let other = GREETING.replace("good morning", "good evening");
        let events = hq.change.handle(ChangeInput::Content {
            change: change_of(),
            message: Box::new(message(&other, &[])),
        });
        assert!(events.contains(&ChangeEvent::FieldLeft));
        let toast = said(&events).expect("I am told").clone();
        assert_eq!(toast.tone, ToastTone::Failed, "it stays until I saw it");
        hq.answered(events);
        (hq, toast.about)
    };
    let (mut hq, _) = cut_off("Too long.");
    for typed in [
        "shift-t",
        "j",
        "x",
        "w",
        "r",
        "v",
        "space",
        "enter",
        "backspace",
        "alt-a",
    ] {
        assert_eq!(hq.key(typed), [], "{typed}");
    }
    let first = |hq: &Desktop, key| hq.change.first_command_for(key, Focus::Tab);
    assert_eq!(first(&hq, "cmd-k"), None);
    hq.run(ChangeCommand::SelectAll);
    for typed in ["d", "v"] {
        assert_eq!(hq.key(typed), [], "⌘A is pressed in a field too");
    }

    for (seen, marks) in [("down", "r"), ("escape", "v")] {
        let (mut hq, about) = cut_off("");
        assert_eq!(hq.key(seen), [ChangeEvent::Unsay(about)], "{seen}");
        assert_eq!(first(&hq, "shift-t"), None, "{seen}");
        assert_eq!(first(&hq, marks), None, "{seen}");
        let command = hq.change.command_for(marks, Focus::Tab);
        let marked = hq.run(command.expect("a command of Changes"));
        assert!(
            matches!(marked[..], [ChangeEvent::MarkAsked(_)]),
            "{marks} is a command again, and not {marked:?}"
        );
    }
    let (mut hq, about) = cut_off("");
    hq.change.handle(ChangeInput::Dismissed(about));
    assert_eq!(first(&hq, "shift-t"), None, "its cross says so");
    let (mut hq, _) = cut_off("");
    hq.clicks(unified(8, 0));
    assert!(added_at(&hq.key("b")).is_some(), "a click says so too");
}

#[test]
fn a_field_that_i_leave_for_another_tab_or_another_row_says_nothing_and_leaves_the_keys_alone() {
    let row = || RowId::new("worktree:/work/greeting");
    let is = |tab| ChangeInput::Tab {
        row: row(),
        tab,
        by: SelectedBy::Itself,
    };
    let leaves = [
        is(Attention::Behind),
        ChangeInput::Show {
            subject: Subject::one(RowId::new("worktree:/work/other"), change_of()),
            by: SelectedBy::Itself,
        },
    ];
    for leaves in leaves {
        for in_the_list in [false, true] {
            let mut hq = Desktop::in_one_column();
            hq.change.handle(is(Attention::InFront));
            hq.clicks(unified(3, 0));
            hq.key("c");
            hq.types("Too long.");
            if in_the_list {
                hq.key("enter");
                hq.run(ChangeCommand::InTheList(ListCommand::Toggle));
                hq.run(ChangeCommand::InTheList(ListCommand::WriteWords));
            }

            let events = hq.change.handle(leaves.clone());

            assert!(events.contains(&ChangeEvent::FieldLeft), "{leaves:?}");
            assert_eq!(said(&events), None, "{leaves:?}");
            hq.answered(events);
            let back = hq.change.handle(is(Attention::InFront));
            assert_eq!(said(&back), None);
            let first = hq.change.first_command_for("shift-t", Focus::Tab);
            assert_eq!(first, None, "{leaves:?}");
        }
    }
}

#[test]
fn the_keys_wait_no_longer_once_i_went_to_another_tab() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    hq.key("c");
    let other = GREETING.replace("good morning", "good evening");
    let content = ChangeInput::Content {
        change: change_of(),
        message: Box::new(message(&other, &[])),
    };
    let events = hq.change.handle(content);
    let about = said(&events).expect("I am told").about.clone();

    let events = hq.change.handle(ChangeInput::Tab {
        row: RowId::new("worktree:/work/greeting"),
        tab: Attention::Behind,
        by: SelectedBy::Itself,
    });

    assert!(events.contains(&ChangeEvent::Unsay(about)), "{events:?}");
}

#[test]
fn a_field_stays_when_the_code_gets_another_width() {
    let mut hq = Desktop::over(DiffStyle::SplitWhenWide, GREETING);
    let resized = |hq: &mut Desktop, columns| {
        let events = hq.change.handle(ChangeInput::CodeResized { columns });
        assert_eq!(said(&events), None);
        events
    };
    resized(&mut hq, 80);
    hq.clicks(unified(3, 0));
    hq.key("c");
    hq.types("Too long.");
    for columns in [400, 80, 400] {
        resized(&mut hq, columns);
        assert!(hq.files().words.is_some(), "{columns}");
    }
    assert_eq!(added_at(&hq.key("enter")), Some(new(lines(5, 1))));

    // Old and new lines at once are on no side of two columns, so the words are kept where I wrote them.
    let mut hq = Desktop::over(DiffStyle::SplitWhenWide, GREETING);
    resized(&mut hq, 80);
    hq.selects(unified(2, 0), unified(3, 8));
    hq.key("c");
    hq.types("Too long.");
    let events = resized(&mut hq, 400);
    assert!(events.contains(&ChangeEvent::FieldLeft));
    assert!(added_at(&events).is_some_and(|it| it.old.is_some() && it.new.is_some()));
    let first = hq.change.first_command_for("shift-t", Focus::Tab);
    assert_eq!(first, None, "it was my own doing");
}

#[test]
fn the_letters_are_commands_at_once_when_i_left_the_field_myself() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 0));
    hq.key("c");
    hq.types("Too long.");
    let events = hq.change.handle(ChangeInput::Show {
        subject: Subject::one(
            RowId::new("worktree:/work/other"),
            ChangeRef {
                branch: "other".to_owned(),
                ..change_of()
            },
        ),
        by: SelectedBy::Me,
    });
    assert!(events.contains(&ChangeEvent::FieldLeft));
    assert_eq!(hq.change.first_command_for("shift-t", Focus::Tab), None);
}

#[test]
fn each_made_up_stamp_is_on_code_that_the_window_shows() {
    let fixture = fixtures::changes().remove(0);
    for style in [DiffStyle::Unified, DiffStyle::Split] {
        let mut change = ChangeState::with_options(ChangeOptions {
            scope: DiffScope::AllFiles,
            ..ChangeOptions::default()
        });
        change.handle(ChangeInput::Show {
            subject: Subject::one(RowId::new("worktree:/work/api"), fixture.change.clone()),
            by: SelectedBy::Me,
        });
        change.handle(ChangeInput::Content {
            change: fixture.change.clone(),
            message: Box::new(fixture.message.clone()),
        });
        change.handle(ChangeInput::Command(ChangeCommand::LayOut { style }));
        for number in 1..=8 {
            let choose = ChangeCommand::ChooseStamp {
                change: fixture.change.clone(),
                number,
            };
            change.handle(ChangeInput::Command(ChangeCommand::EndSelection));
            change.handle(ChangeInput::Command(choose));
            let ChangeView::Files(files) = change.view() else {
                panic!("the change has files");
            };
            assert!(files.selection.is_some(), "{number} in {style:?}");
        }
    }
}

/// The right button goes down on `on`.
fn opens(hq: &mut Desktop, on: RingOn) {
    let opens = Opens {
        key: 1,
        pressed: spot(0, 0),
        window: WindowPoint::new(1440, 860),
        longest_word: 70,
    };
    assert_eq!(hq.run(ChangeCommand::OpenRing { on, opens }), []);
}

/// So far to the right and down from where the ring was opened.
fn spot(x: i32, y: i32) -> WindowPoint {
    WindowPoint::new(700 + x, 400 + y)
}

fn lets_go(hq: &mut Desktop, x: i32, y: i32) -> Vec<ChangeEvent> {
    let at = spot(x, y);
    let events = hq.run(ChangeCommand::Ring(RingInput::Released { at }));
    hq.answered(events)
}

#[test]
fn every_way_of_the_ring_does_what_its_letter_does() {
    for (way, letter) in Way::ALL.into_iter().zip("wtkrbodm".chars()) {
        let mut by_letter = Desktop::in_one_column();
        by_letter.clicks(unified(3, 7));
        let expected = by_letter.key(&letter.to_string());
        assert!(added_at(&expected).is_some(), "{letter}");

        let mut hq = Desktop::in_one_column();
        opens(&mut hq, RingOn::Code(unified(3, 7)));
        let (across, down) = way.direction();
        let (x, y) = ((across * 60.) as i32, (down * 60.) as i32);
        assert_eq!(lets_go(&mut hq, x, y), expected, "{letter}");
        assert_eq!(hq.change.stamps().ring, None);
        assert!(hq.files().selection.is_some(), "the mark stays");
    }
}

#[test]
fn what_is_in_the_row_does_what_its_letter_does() {
    for (letter, x) in [("p", -63), ("u", -21), ("c", 21), ("v", 63)] {
        let mut by_letter = Desktop::in_one_column();
        opens(&mut by_letter, RingOn::Code(unified(3, 7)));
        let expected = by_letter.key(letter);
        assert_eq!(by_letter.change.stamps().ring, None);

        let mut hq = Desktop::in_one_column();
        opens(&mut hq, RingOn::Code(unified(3, 7)));
        assert_eq!(lets_go(&mut hq, 0, 0), []);
        let at = spot(x, 133);
        let clicked = hq.run(ChangeCommand::Ring(RingInput::Clicked { at }));
        assert_eq!(hq.answered(clicked), expected, "{letter}");
        assert_eq!(hq.change.stamps().ring, None);
    }
}

#[test]
fn v_says_that_voice_is_not_there_with_the_ring_or_code_selected_and_not_on_a_marked_line() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 7));
    assert_eq!(hq.change.first_command_for("v", Focus::Tab), None);
    let says_so = |events: &[ChangeEvent]| {
        let toast = said(events).expect("a toast");
        assert_eq!(
            (events.len(), toast.title.as_str()),
            (1, "Voice is not there yet")
        );
    };
    opens(&mut hq, RingOn::Code(unified(3, 7)));
    says_so(&hq.key("v"));

    let mut hq = Desktop::in_one_column();
    hq.selects(unified(3, 8), unified(3, 16));
    let selected = hq.files().selection;
    says_so(&hq.key("v"));
    assert_eq!(hq.files().selection, selected, "it stays for a stamp");
}

#[test]
fn the_ring_is_about_the_selection_when_i_press_on_that_and_else_about_the_line() {
    let mut hq = Desktop::in_one_column();
    hq.selects(unified(3, 8), unified(3, 16));
    let selected = hq.files().selection;
    opens(&mut hq, RingOn::Code(unified(3, 10)));
    assert_eq!(hq.files().selection, selected);
    lets_go(&mut hq, 0, 0);
    hq.run(ChangeCommand::Ring(RingInput::Close));
    assert_eq!(hq.files().selection, selected, "nothing was changed");

    opens(&mut hq, RingOn::Code(unified(3, 20)));
    let marked = hq.files().selection.expect("the line is marked");
    assert!(marked.is_empty());
    assert_eq!(marked.rows(), 3..4);
}

#[test]
fn any_other_key_closes_the_ring_and_does_nothing_else() {
    for key in ["escape", "j", "x", "cmd-shift-d", "enter"] {
        let mut hq = Desktop::in_one_column();
        opens(&mut hq, RingOn::Code(unified(3, 7)));
        assert!(hq.change.stamps().ring.is_some());
        assert_eq!(hq.key(key), [], "{key}");
        assert_eq!(hq.change.stamps().ring, None);
        assert!(hq.files().selection.is_some(), "the mark stays");
    }
}

#[test]
fn the_ring_closes_when_what_it_is_about_ends() {
    let mut hq = Desktop::in_one_column();
    opens(&mut hq, RingOn::Code(unified(3, 7)));
    hq.run(ChangeCommand::ToggleLayout);
    assert_eq!(hq.change.stamps().ring, None);
    assert_eq!(lets_go(&mut hq, 60, 0), [], "and sets nothing any more");
}

#[test]
fn a_push_closes_the_ring_only_when_it_changes_what_that_is_about() {
    let pushed = GREETING.replace("goodbye()", "farewell()");
    for (row, stays) in [(3, true), (8, false)] {
        let mut hq = Desktop::in_one_column();
        opens(&mut hq, RingOn::Code(unified(row, 7)));
        hq.arrives(message(&pushed, &[]));
        assert_eq!(hq.change.stamps().ring.is_some(), stays, "{row}");
        assert_eq!(hq.files().selection.is_some(), stays, "{row}");
    }
}

#[test]
fn the_ring_keeps_the_words_that_i_was_writing() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(3, 7));
    hq.key("c");
    let words = WrittenText::new("too long");
    hq.run(ChangeCommand::WordsTyped { words });
    let on = RingOn::Code(unified(3, 7));
    let opens = Opens {
        key: 1,
        pressed: spot(0, 0),
        window: WindowPoint::new(1440, 860),
        longest_word: 70,
    };
    let events = hq.run(ChangeCommand::OpenRing { on, opens });
    hq.answered(events);
    assert_eq!(hq.files().words, None);
    assert!(hq.change.stamps().ring.is_some());
    hq.key("b");
    let stamps = hq.stamps();
    let stamps: Vec<_> = stamps
        .iter()
        .map(|(_, kind, words)| (*kind, *words))
        .collect();
    assert_eq!(stamps, [(Some(StampKind::Bad), Some("too long"))]);
}

#[test]
fn a_ring_on_a_stamp_that_runs_past_the_code_opens_nothing_and_says_why() {
    let mut hq = Desktop::in_one_column();
    // Its first line is in the first hunk, and its last one between the two.
    let long = thread(1, StampKind::Bad, new(lines(5, 10)), Stands::NotSent);
    hq.arrives(message(GREETING, &[long]));
    hq.clicks(unified(8, 6));
    let marked = hq.files().selection;
    let opens = Opens {
        key: 1,
        pressed: spot(0, 0),
        window: WindowPoint::new(1440, 860),
        longest_word: 70,
    };
    let on = RingOn::Stamp {
        change: change_of(),
        number: 1,
    };
    let events = hq.run(ChangeCommand::OpenRing { on, opens });
    assert_eq!(
        said(&events).expect("a toast").title,
        "The ring did not open"
    );
    assert_eq!(hq.change.stamps().ring, None);
    assert_eq!(lets_go(&mut hq, -60, 0), [], "the marked line gets nothing");
    assert_eq!(hq.files().selection, marked);
}
