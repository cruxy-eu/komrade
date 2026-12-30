//! Taking back what I wrote on the code, and setting it again.

use komrade_hq_change::{ChangeCommand, ChangeEvent, ChangeInput, NotWritten, Write};
use komrade_hq_shell::Undo;
use komrade_review_api::{DraftError, StampKind, Stands, WrittenText};

use super::{Desktop, GREETING, asked, lines, message, new, said, thread, unified};

/// What `⌘Z` does, before review answered.
fn takes_back(hq: &mut Desktop) -> Vec<ChangeEvent> {
    let input = match hq.history.undo().expect("something is there to take back") {
        Undo::Send(sends) => ChangeInput::Sets(sends),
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
    let events = hq.takes(ChangeInput::Sets(sends));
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

#[test]
fn an_undo_that_review_refuses_says_so_and_its_step_goes() {
    let refused = NotWritten::Refused(DraftError::NotSaved);
    let not_answered = NotWritten::NotAnswered {
        reason: "no daemon answers".to_owned(),
    };
    for (why, stays) in [(refused, false), (not_answered, true)] {
        let mut hq = Desktop::in_one_column();
        hq.clicks(unified(2, 0));
        hq.key("d");
        takes_back(&mut hq);
        let events = hq.takes(ChangeInput::Written(Err(why)));

        let title = said(&events).map(|it| it.title.as_str());
        assert_eq!(title, Some("It was not taken back"));
        assert_eq!(hq.history.can_undo(), stays);
    }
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
