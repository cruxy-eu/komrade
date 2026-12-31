//! Taking back what I wrote on the code, and setting it again.

use komrade_control_api::{Change, Revision, StreamMessage};
use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ListAt, ListCommand, Mailed, NotWritten, Since, Write,
    Wrote,
};
use komrade_hq_shell::{ChangeRef, Toast, ToastButton, Undo};
use komrade_review_api::{
    AddComment, ChangeComment, ContentChange, DraftError, Given, NamedThread, OnThePlace, Place,
    ResolveThread, Says, StampKind, Stands, Threads, Timestamp, Words, WrittenText,
};

use super::list::taken;
use super::{Desktop, GREETING, asked, change_of, lines, message, new, said, thread, unified};

/// What `⌘Z` does, before review answered.
fn takes_back(hq: &mut Desktop) -> Vec<ChangeEvent> {
    let input = match hq.history.undo().expect("something is there to take back") {
        Undo::Send(sends) => ChangeInput::Sets(Box::new(sends)),
        Undo::WhenAnswered(step) => ChangeInput::TakeBack(step),
        other => panic!("nobody asked me anything: {other:?}"),
    };
    hq.takes(input)
}

fn undo(hq: &mut Desktop) -> Vec<ChangeEvent> {
    let events = takes_back(hq);
    hq.answered(events)
}

fn redo(hq: &mut Desktop) -> Vec<ChangeEvent> {
    let sends = hq.history.redo().expect("something was taken back");
    let events = hq.takes(ChangeInput::Sets(Box::new(sends)));
    hq.answered(events)
}

type Stamps = Vec<(u32, Option<StampKind>, Option<String>)>;

fn stamps(hq: &Desktop) -> Stamps {
    let stamps = hq.stamps().into_iter();
    stamps
        .map(|(number, kind, words)| (number, kind, words.map(str::to_owned)))
        .collect()
}

#[test]
fn each_thing_that_i_wrote_goes_back_and_comes_again_with_its_number() {
    let mut hq = Desktop::in_one_column();
    let mut stood = vec![stamps(&hq)];
    hq.clicks(unified(2, 0));
    hq.key("d");
    stood.push(stamps(&hq));
    hq.key("w");
    stood.push(stamps(&hq));
    hq.key("c");
    hq.types("Is this right?");
    hq.key("enter");
    stood.push(stamps(&hq));
    hq.key("u");
    stood.push(stamps(&hq));
    let words = Some("Is this right?".to_owned());
    assert_eq!(
        stood,
        [
            vec![],
            vec![(1, Some(StampKind::PutBack), None)],
            vec![(2, Some(StampKind::Why), None)],
            vec![(3, Some(StampKind::Why), words)],
            vec![],
        ]
    );

    for _ in 0..2 {
        for stood in stood.iter().rev().skip(1) {
            undo(&mut hq);
            assert_eq!(stamps(&hq), *stood);
        }
        assert!(!hq.history.can_undo());
        for stood in &stood[1..] {
            redo(&mut hq);
            assert_eq!(stamps(&hq), *stood);
        }
        assert!(!hq.history.can_redo());
    }
}

#[test]
fn a_stamp_that_i_take_back_before_review_answered_goes_and_the_one_before_it_stays() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(2, 0));
    hq.key("d");
    hq.clicks(unified(3, 0));
    let kind = StampKind::Bad;
    let first = hq.run(ChangeCommand::Stamp { kind });

    assert_eq!(takes_back(&mut hq), []);
    let kind = StampKind::Test;
    assert_eq!(hq.run(ChangeCommand::Stamp { kind }), []);
    let events = hq.answered(first);

    let asked = asked(&events);
    assert!(
        matches!(asked[..], [Write::Add(_), Write::Delete(it), Write::Add(_)] if it.comment == 2),
        "in the order of my keys, and not {asked:?}"
    );
    let both = [
        (1, Some(StampKind::PutBack), None),
        (3, Some(StampKind::Test), None),
    ];
    assert_eq!(hq.stamps(), both);
    undo(&mut hq);
    assert_eq!(hq.stamps(), both[..1]);
}

#[test]
fn the_same_stamp_again_is_no_step() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(2, 0));
    hq.key("d");
    undo(&mut hq);
    hq.key("u");
    assert!(hq.history.can_redo() && !hq.history.can_undo());
}

#[test]
fn sending_drops_the_steps_of_what_was_sent_with_those_of_what_it_replaced() {
    let mut hq = Desktop::in_one_column();
    let agents = super::list::agents(&[("one", "claude")]);
    hq.takes(agents);
    hq.clicks(unified(2, 0));
    hq.key("d");
    hq.key("w");
    let events = hq.run(ChangeCommand::Send);
    let events = hq.answered(events);
    assert_eq!(said(&events), None);

    assert!(!hq.history.can_undo() && !hq.history.can_redo());
}

const MY_WORDS: &str = "Is this right?";

/// I wrote [`MY_WORDS`] next to a stamp.
fn with_my_words() -> Desktop {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(2, 0));
    hq.key("d");
    hq.key("c");
    hq.types(MY_WORDS);
    hq.key("enter");
    hq
}

/// What I am told when review answers `why`, with what its button copies.
fn told(hq: &mut Desktop, why: NotWritten) -> (Toast, Option<String>) {
    let events = hq.takes(ChangeInput::Written(Err(why)));
    let toast = said(&events).expect("I am told").clone();
    let copies = toast.button.as_ref().map(|button| match button {
        ToastButton::Copies(button) => button.copies.clone(),
        ToastButton::Shows { label } => panic!("it copies, and does not {label}"),
    });
    (toast, copies)
}

/// Another window has `comment` say `says`, or writes it anew on the place of my stamp.
fn another_window(hq: &mut Desktop, comment: Option<u32>, says: Says) {
    let ChangeRef { repository, branch } = change_of();
    let write = match comment {
        Some(comment) => Write::Change(ChangeComment {
            repository,
            branch,
            comment,
            says,
            saw: seen(hq, comment),
        }),
        None => Write::Add(AddComment {
            repository,
            branch,
            head: "1".repeat(40),
            path: super::PATH.to_owned(),
            place: Place {
                old: Some(lines(5, 1)),
                new: None,
            },
            says,
            saw: OnThePlace::Nothing,
        }),
    };
    hq.desk.write(write, Timestamp::UNIX_EPOCH).unwrap();
}

/// The stream tells this window of it.
fn hears(hq: &mut Desktop) {
    let threads = hq.desk.threads_on(&change_of());
    hq.arrives(threads);
}

/// What `comment` says, as the other window sees it.
fn seen(hq: &mut Desktop, comment: u32) -> Says {
    let StreamMessage::Change(said) = hq.desk.threads_on(&change_of()) else {
        panic!("a change of the threads");
    };
    let ContentChange::ThreadsChanged {
        threads: Threads::Ready { threads },
    } = said.change
    else {
        panic!("the threads");
    };
    let mut threads = threads.into_iter().map(|it| it.thread.comment);
    let comment = threads
        .find(|it| it.number == comment)
        .expect("it is there");
    Says {
        stamp: comment.stamp.map(|stamp| stamp.kind),
        words: comment.words,
        suggestion: comment.suggestion,
    }
}

fn with_words(stamp: Option<StampKind>, text: &str) -> Says {
    Says {
        stamp,
        words: Some(Words {
            text: WrittenText::new(text),
            given: Given::Typed,
        }),
        suggestion: None,
    }
}

const NOT_MINE: &str = "What stands there was changed since, so it stays as it is.";

#[test]
fn an_undo_leaves_the_words_that_another_window_wrote_on_my_stamp() {
    let stamped = |keys: &[&str]| {
        let mut hq = Desktop::in_one_column();
        hq.clicks(unified(2, 0));
        for key in keys {
            hq.key(key);
        }
        hq
    };
    let without_my_words = || {
        let mut hq = with_my_words();
        hq.key("c");
        hq.types("");
        hq.key("enter");
        hq
    };
    // The undo takes it off, puts back the one that it replaced, or puts back what it said.
    for mut hq in [stamped(&["d"]), stamped(&["d", "w"]), without_my_words()] {
        let number = stamps(&hq)[0].0;
        let says = with_words(Some(StampKind::PutBack), "Theirs");
        another_window(&mut hq, Some(number), says);
        hears(&mut hq);
        let theirs = stamps(&hq);
        assert_eq!(theirs[0].2.as_deref(), Some("Theirs"));

        let events = undo(&mut hq);
        assert_eq!(stamps(&hq), theirs);
        let toast = said(&events).expect("I am told");
        assert_eq!(toast.title, "It was not taken back");
        assert!(format!("{toast:?}").contains(NOT_MINE), "{toast:?}");
    }
}

#[test]
fn a_redo_leaves_the_words_that_another_window_wrote_on_the_place() {
    let mut hq = with_my_words();
    undo(&mut hq);
    undo(&mut hq);
    assert_eq!(stamps(&hq), []);
    another_window(&mut hq, None, with_words(None, "Theirs"));
    hears(&mut hq);
    let theirs = stamps(&hq);
    assert_eq!(theirs.len(), 1);

    let events = redo(&mut hq);
    assert_eq!(stamps(&hq), theirs);
    let toast = said(&events).expect("I am told");
    assert_eq!(toast.title, "It was not set again");
    assert!(format!("{toast:?}").contains(NOT_MINE), "{toast:?}");
}

#[test]
fn the_words_that_i_wrote_last_can_be_copied_when_another_window_wrote_over_them() {
    const LAST: &str = "Is this wrong?";
    let written_over = |hq: &mut Desktop| {
        let number = stamps(hq)[0].0;
        let says = with_words(Some(StampKind::PutBack), "Theirs");
        another_window(hq, Some(number), says);
        hears(hq);
    };
    let copied = |events: &[ChangeEvent]| {
        let button = said(events).and_then(|toast| toast.button.as_ref());
        super::copies(button.expect("my words")).to_owned()
    };
    let twice = || {
        let mut hq = with_my_words();
        hq.key("c");
        hq.types(LAST);
        hq.key("enter");
        hq
    };

    let mut hq = twice();
    written_over(&mut hq);
    assert_eq!(copied(&undo(&mut hq)), LAST);

    let mut hq = twice();
    undo(&mut hq);
    assert_eq!(stamps(&hq)[0].2.as_deref(), Some(MY_WORDS));
    written_over(&mut hq);
    assert_eq!(copied(&redo(&mut hq)), LAST);
}

/// I set a stamp, and another window writes on it. This one does not hear it yet.
fn with_words_that_i_did_not_hear_of() -> (Desktop, Stamps) {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(2, 0));
    hq.key("d");
    another_window(
        &mut hq,
        Some(1),
        with_words(Some(StampKind::PutBack), "Theirs"),
    );
    let theirs = vec![(1, Some(StampKind::PutBack), Some("Theirs".to_owned()))];
    (hq, theirs)
}

/// What the toast of `events` says under its title.
fn reason(events: &[ChangeEvent]) -> &str {
    &said(events).expect("I am told").reason
}

#[test]
fn a_key_on_a_stamp_leaves_the_words_that_i_did_not_see_there() {
    // It takes the stamp off, and it puts another one in its place.
    for key in ["u", "w"] {
        let (mut hq, theirs) = with_words_that_i_did_not_hear_of();
        let events = hq.key(key);
        assert_eq!(reason(&events), NOT_MINE, "{key}");
        hears(&mut hq);
        assert_eq!(stamps(&hq), theirs, "{key}");
    }
}

#[test]
fn open_again_takes_the_place_of_what_i_saw_there_and_leaves_what_i_did_not() {
    for i_heard in [true, false] {
        let mut hq = Desktop::in_one_column();
        hq.clicks(unified(2, 0));
        hq.key("d");
        let ChangeRef { repository, branch } = change_of();
        let resolve = Write::Resolve(ResolveThread {
            repository,
            branch,
            named: NamedThread::Thread(1),
        });
        hq.desk.write(resolve, Timestamp::UNIX_EPOCH).unwrap();
        hears(&mut hq);
        another_window(&mut hq, None, with_words(None, "Theirs"));
        if i_heard {
            hears(&mut hq);
        }
        hq.run(ChangeCommand::InTheList(ListCommand::Toggle));

        let (change, thread) = (change_of(), 1);
        let at = ListAt::Thread { change, thread };
        let events = hq.run(ChangeCommand::InTheList(ListCommand::AskAgain(at)));
        let events = hq.answered(events);
        hears(&mut hq);
        if i_heard {
            assert_eq!(said(&events), None);
            assert_eq!(stamps(&hq), [(3, Some(StampKind::PutBack), None)]);
            undo(&mut hq);
        } else {
            assert_eq!(reason(&events), NOT_MINE);
            assert_eq!(said(&events).unwrap().title, "It was not asked again");
        }
        assert_eq!(stamps(&hq), [(2, None, Some("Theirs".to_owned()))]);
    }
}

#[test]
fn the_words_of_a_field_leave_the_ones_that_came_there_since_i_opened_it() {
    // I write others, and I take mine away.
    for mine in ["Mine", ""] {
        let mut hq = with_my_words();
        let (number, ..) = stamps(&hq)[0];
        hq.key("c");
        let says = with_words(Some(StampKind::PutBack), "Theirs");
        another_window(&mut hq, Some(number), says);
        hears(&mut hq);
        let theirs = stamps(&hq);
        hq.types(mine);

        let events = hq.key("enter");
        assert_eq!(stamps(&hq), theirs);
        assert_eq!(reason(&events), NOT_MINE);
        let toast = said(&events).unwrap();
        assert_eq!(toast.title, "My words were not kept");
        let copies = toast.button.as_ref().map(super::copies);
        assert_eq!(copies, Some(mine).filter(|it| !it.is_empty()));
    }
}

#[test]
fn the_field_opens_with_what_is_there_once_an_undo_that_waits_is_done() {
    let stamp = Some(StampKind::PutBack);
    let field = |hq: &Desktop| hq.files().words.as_ref().unwrap().words.as_str().to_owned();
    // Review answered my words before I took them back, or not yet.
    for was_answered in [true, false] {
        let mut hq = Desktop::in_one_column();
        hq.clicks(unified(2, 0));
        hq.key("d");
        hq.key("c");
        hq.types(MY_WORDS);
        let waits = if was_answered {
            hq.key("enter");
            takes_back(&mut hq)
        } else {
            let writes = hq.run(ChangeCommand::KeepWords);
            assert_eq!(takes_back(&mut hq), []);
            writes
        };

        hq.key("c");
        assert_eq!(field(&hq), "");
        hq.types("Others");
        assert!(asked(&hq.key("enter")).is_empty(), "it waits");
        let events = hq.answered(waits);
        assert_eq!(said(&events), None);
        let [(_, kind, words)] = &stamps(&hq)[..] else {
            panic!("one stamp is there");
        };
        assert_eq!((*kind, words.as_deref()), (stamp, Some("Others")));
    }
}

#[test]
fn the_field_opens_empty_when_what_is_there_is_about_to_go() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(2, 0));
    hq.key("c");
    hq.types(MY_WORDS);
    hq.key("enter");
    let goes = takes_back(&mut hq);

    hq.key("c");
    hq.types("Others");
    assert!(asked(&hq.key("enter")).is_empty(), "it waits");
    let events = hq.answered(goes);
    assert_eq!(said(&events), None);
    let [(_, None, Some(words))] = &stamps(&hq)[..] else {
        panic!("my words are there alone");
    };
    assert_eq!(words, "Others");
}

#[test]
fn the_first_words_on_a_place_leave_the_ones_that_came_there_since_i_opened_the_field() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(2, 0));
    hq.key("c");
    another_window(&mut hq, None, with_words(None, "Theirs"));
    hears(&mut hq);
    let theirs = stamps(&hq);
    hq.types("Mine");

    let events = hq.key("enter");
    assert_eq!(stamps(&hq), theirs);
    let copies = said(&events).and_then(|it| it.button.as_ref());
    assert_eq!(copies.map(super::copies), Some("Mine"));
}

fn what_passes() -> [NotWritten; 5] {
    let path = "src/lib.rs".to_owned();
    [
        NotWritten::Refused(DraftError::NotSaved),
        NotWritten::Refused(DraftError::NoFiles),
        // The daemon may have started just now.
        is_not_known(),
        NotWritten::Refused(DraftError::FileNotRead { path }),
        NotWritten::NotAnswered {
            reason: "No daemon answers.".to_owned(),
        },
    ]
}

/// It passes, unless the change left the inbox.
fn is_not_known() -> NotWritten {
    let ChangeRef { repository, branch } = change_of();
    NotWritten::Refused(DraftError::UnknownChange { repository, branch })
}

#[test]
fn an_undo_stays_when_what_stands_in_its_way_passes_and_brings_my_words_back_later() {
    let mut hq = with_my_words();
    let written = stamps(&hq);
    hq.key("u");
    for why in what_passes() {
        takes_back(&mut hq);
        let (toast, _) = told(&mut hq, why);
        assert_eq!(toast.title, "It was not taken back");
        assert!(
            toast.reason.ends_with(". ⌘Z tries it once more."),
            "{toast:?}"
        );
        assert!(hq.history.can_undo());
    }
    undo(&mut hq);
    assert_eq!(stamps(&hq), written);
}

#[test]
fn a_redo_stays_when_what_stands_in_its_way_passes_and_my_words_can_be_copied() {
    let mut hq = with_my_words();
    let written = stamps(&hq);
    undo(&mut hq);
    for why in what_passes() {
        let sends = hq.history.redo().expect("it can be set again");
        hq.takes(ChangeInput::Sets(Box::new(sends)));
        let (toast, copies) = told(&mut hq, why);
        assert_eq!(toast.title, "It was not set again");
        assert!(
            toast.reason.ends_with(". ⇧⌘Z tries it once more."),
            "{toast:?}"
        );
        assert_eq!(copies.as_deref(), Some(MY_WORDS));
    }
    redo(&mut hq);
    assert_eq!(stamps(&hq), written);
}

#[test]
fn a_step_that_is_refused_for_good_goes_and_hands_me_the_words_that_it_had() {
    // The undo that brings them back, and the one that takes them away where they are not any more.
    for takes_off in [true, false] {
        let mut hq = with_my_words();
        if takes_off {
            hq.key("u");
        }
        hq.takes(ChangeInput::Gone(vec![change_of()]));
        takes_back(&mut hq);
        let (toast, copies) = told(&mut hq, is_not_known());
        assert_eq!(toast.title, "It was not taken back");
        assert_eq!(copies.as_deref(), Some(MY_WORDS));

        takes_back(&mut hq);
        let (other, _) = told(&mut hq, is_not_known());
        assert_ne!(toast.about, other.about, "nothing takes the place of it");
    }
}

#[test]
fn an_undo_on_a_change_that_left_and_is_back_while_i_look_at_it_can_be_tried_once_more() {
    let mut hq = with_my_words();
    hq.key("u");
    hq.takes(ChangeInput::Gone(vec![change_of()]));
    hq.arrives(message(GREETING, &[]));
    takes_back(&mut hq);
    let (toast, _) = told(&mut hq, is_not_known());
    let passes = toast.reason.ends_with(". ⌘Z tries it once more.");
    assert!(passes, "{toast:?}");
    assert!(hq.history.can_undo());
}

#[test]
fn a_message_from_before_a_change_left_does_not_bring_it_back() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(2, 0));
    hq.key("d");
    hq.takes(ChangeInput::Gone(vec![change_of()]));
    hq.arrives(message(GREETING, &[]));
    hq.arrives(StreamMessage::Change(Change {
        revision: Revision::new(1000),
        change: ContentChange::Left,
    }));
    takes_back(&mut hq);
    let (toast, _) = told(&mut hq, is_not_known());
    assert!(!toast.reason.contains("tries it once more"), "{toast:?}");
    assert!(!hq.history.can_undo());
}

#[test]
fn a_step_without_words_that_is_refused_for_good_goes_with_a_word() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(2, 0));
    hq.key("d");
    hq.takes(ChangeInput::Gone(vec![change_of()]));
    takes_back(&mut hq);
    let (toast, copies) = told(&mut hq, is_not_known());
    assert_eq!(
        (toast.title.as_str(), copies),
        ("It was not taken back", None)
    );
    assert!(!hq.history.can_undo());
}

#[test]
fn an_undo_of_what_is_being_sent_is_not_done_also_when_the_mail_refuses_it() {
    let mut hq = with_my_words();
    hq.takes(super::list::agents(&[("one", "claude")]));
    let written = stamps(&hq);
    hq.run(ChangeCommand::Send);
    assert_eq!(takes_back(&mut hq), []);

    let number = written[0].0;
    let events = hq.takes(ChangeInput::Written(taken(&[number], "first", Since::Now)));
    assert!(matches!(asked(&events)[..], [Write::Mail(_)]));
    let toast = said(&events).expect("I am told");
    assert_eq!(toast.title, "It was not taken back");
    assert!(!hq.history.can_undo() && !hq.history.can_redo());

    let reason = "The workspace is gone.".to_owned();
    let refuses = Wrote::Mailed(Mailed::Refused { reason });
    let events = hq.takes(ChangeInput::Written(Ok(refuses)));
    assert!(matches!(asked(&events)[..], [Write::End(_)]));
    let events = hq.takes(ChangeInput::Written(Ok(Wrote::Ended(Vec::new()))));
    assert_eq!(asked(&events), Vec::<&Write>::new());
    assert_eq!(stamps(&hq), written);
}

#[test]
fn what_is_resolved_is_no_step() {
    let sent = Stands::Sent { message: None };
    let mut hq = Desktop::in_one_column();
    let there = thread(1, StampKind::Bad, new(lines(5, 1)), sent);
    hq.arrives(message(GREETING, &[there]));
    hq.clicks(unified(3, 0));
    let asks = hq.run(ChangeCommand::TakeOff);
    assert!(matches!(asked(&asks)[..], [Write::Resolve(_)]));
    let refused = Err(NotWritten::Refused(DraftError::NotSaved));
    hq.takes(ChangeInput::Written(refused));
    assert!(!hq.history.can_undo());
}

#[test]
fn no_debug_of_a_step_says_what_i_wrote() {
    let mut hq = Desktop::in_one_column();
    hq.clicks(unified(2, 0));
    hq.key("c");
    let words = WrittenText::new("Is this right?");
    hq.run(ChangeCommand::WordsTyped { words });
    hq.key("enter");
    assert!(hq.history.can_undo());
    assert!(!format!("{:?}", hq.history).contains("right"));
}

#[test]
fn a_stamp_that_is_on_its_way_is_no_refusal_however_often_i_press_the_key() {
    let mut hq = with_my_words();
    let written = stamps(&hq);
    let on_its_way = || NotWritten::Refused(DraftError::OnItsWay { comment: 1 });
    for _ in 0..3 {
        takes_back(&mut hq);
        let (toast, _) = told(&mut hq, on_its_way());
        assert!(
            toast.reason.ends_with("⌘Z tries it once more."),
            "{toast:?}"
        );
        assert!(!toast.reason.contains("omment 1"), "{toast:?}");
        assert_eq!(stamps(&hq), written);
    }
    undo(&mut hq);
    assert_ne!(stamps(&hq), written);
}

#[test]
fn a_step_that_is_refused_twice_for_the_same_reason_goes_with_my_words_in_the_toast() {
    let no_files = || NotWritten::Refused(DraftError::NoFiles);
    let mut hq = with_my_words();
    hq.key("u");
    takes_back(&mut hq);
    let (first, _) = told(&mut hq, no_files());
    assert!(
        first.reason.ends_with("⌘Z tries it once more."),
        "{first:?}"
    );

    takes_back(&mut hq);
    let (second, copies) = told(&mut hq, no_files());
    assert_eq!(second.title, "It was not taken back");
    assert!(second.reason.starts_with("Put back on "), "{second:?}");
    let Some(ToastButton::Copies(button)) = &second.button else {
        panic!("it copies my words");
    };
    assert_eq!(button.over_it(), Some(MY_WORDS));
    assert!(!second.reason.contains("once more"), "{second:?}");
    assert_eq!(copies.as_deref(), Some(MY_WORDS));

    // The one before it is what the key takes back now.
    takes_back(&mut hq);
    let (before, _) = told(&mut hq, no_files());
    assert!(
        before.reason.ends_with("⌘Z tries it once more."),
        "{before:?}"
    );
}
