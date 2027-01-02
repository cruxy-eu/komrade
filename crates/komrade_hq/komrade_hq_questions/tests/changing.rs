//! Another answer to a question whose agent has one already.

use chrono::TimeDelta;
use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_questions::{
    Another, AnswerIs, AnswerOutcome, Deletion, Field, Filter, ItemId, LogSaid, PartGiven,
    QuestionText, QuestionsCommand, QuestionsEvent, QuestionsInput, QuestionsState, RowIs, RowView,
    Shown, Undoing, WritingIs, fixtures, words,
};
use komrade_hq_shell::{Focus, Timestamp, Zone};
use komrade_kernel::SessionId;
use komrade_questions_api::{
    self as api, How, LogPage, Over, Pick, QuestionsChange, ReadLog, Sent,
};
use komrade_sessions_api::{Place, Session, SessionList, TerminalState};

fn at(seconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::seconds(100_000 + seconds)
}

fn id() -> ItemId {
    ItemId::Question(fixtures::id_of("a"))
}

fn number(answer: usize) -> Vec<PartGiven> {
    vec![PartGiven {
        answers: [answer].into(),
        words: None,
    }]
}

/// A question of one part, or of more, to which I answered 1.
fn zone() -> Zone {
    Zone::new(|_| chrono::FixedOffset::east_opt(0).unwrap())
}

fn over(parts: usize) -> Over {
    let text = QuestionText::new;
    let choice = |answer| api::Choice {
        answer: text(answer),
        leads_to: None,
    };
    let part = api::Part {
        title: None,
        text: text("Which one?"),
        background: None,
        choices: vec![choice("The old one"), choice("A new one")],
        advice: None,
        pick: Pick::One,
        is_cut: false,
    };
    Over {
        question: api::Question {
            id: fixtures::id_of("a"),
            asker: api::Asker {
                session: SessionId::from("a1b2c3d4"),
                address: "claude@gadgets/store".parse().ok(),
                helper: None,
            },
            refs: Vec::new(),
            standing: api::Standing::StandsStill,
            asked: api::Asked::Choice {
                parts: vec![part; parts],
            },
            facts: api::Facts::default(),
            code: vec![],
            asked_at: at(-100),
        },
        sent: Some(Sent {
            given: vec![number(1).remove(0); parts],
            at: at(-50),
        }),
        how: How::Answered,
        at: at(-49),
        changes: Vec::new(),
    }
}

fn sessions(places: Vec<Place>) -> QuestionsInput {
    let sessions = places.into_iter().map(|place| Session {
        id: SessionId::from("a1b2c3d4"),
        name: "claude".to_owned(),
        place,
        terminal: "gadgets/store/a1b2c3d4".to_owned(),
        state: TerminalState::Live,
        directory: "/work".into(),
        branch: None,
        prompt: None,
        started_at: at(-1000),
        agent: None,
        conversation: None,
        role: komrade_sessions_api::SessionRole::Other,
    });
    let state = SessionList {
        sessions: sessions.collect(),
        terminals: Vec::new(),
    };
    QuestionsInput::Sessions(StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state,
    }))
}

fn in_a_workspace() -> Place {
    Place::Workspace {
        workspace: "gadgets/store".parse().unwrap(),
    }
}

/// I am at this question in `Decided`, and its session is there.
fn at_it(over: Over) -> QuestionsState {
    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(at(0)), at(0));
    let all = StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: api::OpenQuestions {
            over: vec![over.clone()],
            ..api::OpenQuestions::default()
        },
    });
    let page = LogPage {
        questions: vec![over],
        ..LogPage::default()
    };
    for input in [
        QuestionsInput::Said(all),
        sessions(vec![in_a_workspace()]),
        QuestionsInput::Shown(Shown::List),
        QuestionsInput::Command(QuestionsCommand::Show(Filter::Decided)),
        QuestionsInput::LogRead {
            read: ReadLog::default(),
            said: LogSaid::Page(page),
        },
        QuestionsInput::Command(QuestionsCommand::GoTo(id())),
    ] {
        state.handle(input, at(-10));
    }
    state
}

fn does(state: &mut QuestionsState, command: QuestionsCommand, now: i64) -> Vec<QuestionsEvent> {
    state.handle(QuestionsInput::Command(command), at(now))
}

fn row(state: &QuestionsState) -> &RowView {
    state.selected().expect("I am at it")
}

fn answers(events: &[QuestionsEvent]) -> Vec<(&[PartGiven], Option<Timestamp>)> {
    let answers = events.iter().filter_map(|it| match it {
        QuestionsEvent::Answer {
            given, instead_of, ..
        } => Some((given.as_slice(), *instead_of)),
        _ => None,
    });
    answers.collect()
}

#[test]
fn change_opens_the_question_again_and_sends_what_i_say_now_in_the_place_of_the_first() {
    let mut state = at_it(over(1));
    assert_eq!(row(&state).another, Another::Offered);
    assert!(state.view().writing.is_none(), "no key answers it yet");
    does(&mut state, QuestionsCommand::Choose(2), 0);
    assert_eq!(row(&state).mine, None);

    let change = state.command_for("c", Focus::Commands).expect("its key");
    does(&mut state, change, 0);
    assert_eq!(row(&state).another, Another::IsWritten);
    assert!(state.view().writing.is_some() && row(&state).takes_an_answer());
    assert!(!row(&state).is_open(), "nothing waits for me");
    does(&mut state, QuestionsCommand::Choose(2), 0);
    assert_eq!(state.view().filter, Filter::Decided, "I stay there");
    let mine = row(&state).mine.as_ref().expect("its row says it");
    assert_eq!(mine.given, number(2));
    assert_eq!(state.view().leaves, None);
    assert_eq!(row(&state).another, Another::NotOffered);

    state.handle(QuestionsInput::Shown(Shown::Away), at(1));
    let leaves = state.view().leaves.as_ref();
    assert_eq!(leaves.map(|it| &it.mine.given), Some(&number(2)));
    let events = state.handle(QuestionsInput::TimePassed, at(8));
    assert_eq!(answers(&events), [(number(2).as_slice(), Some(at(-50)))]);
}

#[test]
fn the_same_answer_and_esc_leave_the_first_as_it_was() {
    let mut state = at_it(over(1));
    does(&mut state, QuestionsCommand::Change, 0);
    does(&mut state, QuestionsCommand::Choose(1), 0);
    assert_eq!(row(&state).another, Another::Offered);
    assert_eq!(row(&state).mine, None);

    does(&mut state, QuestionsCommand::Change, 0);
    does(&mut state, QuestionsCommand::EnterField, 0);
    let words = QuestionText::new("Neither");
    does(&mut state, QuestionsCommand::Write(words), 0);
    does(&mut state, QuestionsCommand::LeaveField, 0);
    let leave = state.goes_back_by("escape").expect("it leads back");
    assert_eq!(leave, QuestionsCommand::LeaveChange);
    does(&mut state, leave, 0);
    assert_eq!(row(&state).another, Another::Offered);
    let back = state.goes_back_by("escape");
    assert_eq!(back, Some(QuestionsCommand::ShowTable));
    let events = state.handle(QuestionsInput::TimePassed, at(60));
    assert_eq!(answers(&events), []);

    does(&mut state, QuestionsCommand::Change, 60);
    let writing = state.view().writing.as_ref().and_then(|it| it.here());
    assert!(writing.is_some_and(|it| !it.has_a_draft()), "it is anew");
}

#[test]
fn the_same_answer_is_sent_again_when_its_agent_went_on_without_it() {
    let mut without = over(1);
    without.how = How::WentOn;
    let mut state = at_it(without.clone());
    does(&mut state, QuestionsCommand::Change, 0);
    does(&mut state, QuestionsCommand::Choose(1), 0);
    // The daemon says the one before still, which is the same.
    let left = StreamMessage::Change(Change {
        revision: Revision::new(2),
        change: QuestionsChange::QuestionLeft {
            over: Box::new(without),
        },
    });
    state.handle(QuestionsInput::Said(left), at(2));
    let events = state.handle(QuestionsInput::TimePassed, at(8));
    assert_eq!(answers(&events), [(number(1).as_slice(), Some(at(-50)))]);
}

#[test]
fn that_no_agent_reads_my_answer_is_said_once_for_each_answer() {
    let left = |how, changes: &[(i64, api::Reached)]| {
        let mut over = over(1);
        over.how = how;
        let change = |(moment, reached): &(i64, api::Reached)| api::Change {
            sent: Sent {
                given: number(2),
                at: at(*moment),
            },
            reached: *reached,
        };
        over.changes = changes.iter().map(change).collect();
        let over = Box::new(over);
        QuestionsInput::Said(StreamMessage::Change(Change {
            revision: Revision::new(2),
            change: QuestionsChange::QuestionLeft { over },
        }))
    };
    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(at(0)), at(0));
    state.handle(
        QuestionsInput::Said(StreamMessage::Snapshot(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::new(1),
            state: api::OpenQuestions::default(),
        })),
        at(0),
    );
    let mut says = |how, changes: &[_]| {
        let events = state.handle(left(how, changes), at(1));
        let is_said = |it: &&QuestionsEvent| matches!(it, QuestionsEvent::NobodyReads { question, .. } if *question == fixtures::id_of("a"));
        events.iter().filter(is_said).count()
    };
    use api::{How, Reached};
    assert_eq!(says(How::InItsMailbox, &[]), 1);
    assert_eq!(says(How::InItsMailbox, &[]), 0, "it is said already");
    assert_eq!(says(How::InItsMailbox, &[(2, Reached::NotYet)]), 0);
    assert_eq!(says(How::InItsMailbox, &[(2, Reached::ItsMailbox)]), 1);
    assert_eq!(says(How::InItsMailbox, &[(2, Reached::ItsMailbox)]), 0);
    assert_eq!(says(How::Answered, &[(2, Reached::ItsSession)]), 0);
}

/// I answered A from here, typed "Neither of them" to change that, and then went to B and answered it, which did not
/// leave yet.
fn changing_a_while_b_is_held() -> QuestionsState {
    let is_open = |name: &str| {
        let open = fixtures::open_at(at(-500));
        let like = |it: &komrade_hq_questions::OpenQuestion| {
            it.question.id == ItemId::Question(fixtures::id_of("backup"))
        };
        let mut open = open.into_iter().find(like).expect("one to choose in");
        open.question.id = ItemId::Question(fixtures::id_of(name));
        open
    };
    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(at(-100)), at(-100));
    state.handle(
        QuestionsInput::Open(vec![is_open("a"), is_open("b")]),
        at(-100),
    );
    state.handle(QuestionsInput::Shown(Shown::List), at(-100));
    does(&mut state, QuestionsCommand::GoTo(id()), -90);
    does(&mut state, QuestionsCommand::Choose(1), -80);
    let events = state.handle(QuestionsInput::TimePassed, at(-72));
    assert_eq!(answers(&events).len(), 1, "A left");
    let question = fixtures::id_of("a");
    let outcome = AnswerOutcome::Sent;
    state.handle(QuestionsInput::Came { question, outcome }, at(-71));

    // It ended with that, and I am at it in `Decided`.
    let page = LogPage {
        questions: vec![over(1)],
        ..LogPage::default()
    };
    state.handle(sessions(vec![in_a_workspace()]), at(-20));
    does(&mut state, QuestionsCommand::Show(Filter::Decided), -20);
    let read = ReadLog::default();
    let said = LogSaid::Page(page);
    state.handle(QuestionsInput::LogRead { read, said }, at(-20));
    does(&mut state, QuestionsCommand::GoTo(id()), -20);
    does(&mut state, QuestionsCommand::Change, -10);
    let words = QuestionText::new("Neither of them");
    does(&mut state, QuestionsCommand::Write(words), -9);

    does(&mut state, QuestionsCommand::Show(Filter::Open), -8);
    let b = ItemId::Question(fixtures::id_of("b"));
    does(&mut state, QuestionsCommand::GoTo(b), -8);
    does(&mut state, QuestionsCommand::Choose(1), 0);
    state
}

#[test]
fn what_i_typed_for_a_change_stays_while_i_answer_another_question() {
    let mut state = changing_a_while_b_is_held();
    let events = state.handle(QuestionsInput::TimePassed, at(8));
    assert_eq!(answers(&events).len(), 1, "B left");
    does(&mut state, QuestionsCommand::Show(Filter::Decided), 9);
    does(&mut state, QuestionsCommand::Change, 9);
    assert_eq!(here(&state), Some(QuestionText::new("Neither of them")));
}

#[test]
fn what_i_had_typed_is_still_there_when_another_answer_leaves_while_i_change_this_one() {
    let mut state = changing_a_while_b_is_held();
    does(&mut state, QuestionsCommand::Show(Filter::Decided), 1);
    does(&mut state, QuestionsCommand::Change, 2);
    let events = state.handle(QuestionsInput::TimePassed, at(8));
    assert_eq!(answers(&events).len(), 1, "B left");

    does(&mut state, QuestionsCommand::LeaveChange, 9);
    assert_eq!(here(&state), Some(QuestionText::new("Neither of them")));
}

/// I typed "Neither of them" for a question that then became `ended` while I was away, and I am at it in `Decided`.
fn with_a_draft(ended: Over) -> QuestionsState {
    let open = fixtures::open_at(at(-500));
    let is_backup = |it: &komrade_hq_questions::OpenQuestion| {
        it.question.id == ItemId::Question(fixtures::id_of("backup"))
    };
    let mut open = open.into_iter().find(is_backup).expect("it is there");
    open.question.id = id();
    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(at(-100)), at(-100));
    state.handle(QuestionsInput::Open(vec![open]), at(-100));
    state.handle(QuestionsInput::Shown(Shown::List), at(-100));
    does(&mut state, QuestionsCommand::GoTo(id()), -90);
    does(&mut state, QuestionsCommand::EnterField, -80);
    let words = QuestionText::new("Neither of them");
    does(&mut state, QuestionsCommand::Write(words), -80);
    state.handle(QuestionsInput::Shown(Shown::Away), at(-70));

    state.handle(QuestionsInput::Open(Vec::new()), at(-60));
    state.handle(sessions(vec![in_a_workspace()]), at(-60));
    let page = LogPage {
        questions: vec![ended],
        ..LogPage::default()
    };
    state.handle(QuestionsInput::Shown(Shown::List), at(-20));
    does(&mut state, QuestionsCommand::Show(Filter::Decided), -20);
    let read = ReadLog::default();
    let said = LogSaid::Page(page);
    state.handle(QuestionsInput::LogRead { read, said }, at(-20));
    does(&mut state, QuestionsCommand::GoTo(id()), -20);
    state
}

/// The words of mine that are there for the part that I am at.
fn here(state: &QuestionsState) -> Option<QuestionText> {
    let writing = state.view().writing.as_ref();
    writing.and_then(|it| it.here()).map(|it| it.words.clone())
}

#[test]
fn what_i_typed_and_did_not_send_is_at_its_question_when_that_ended_while_i_was_away() {
    // It is answered in its terminal.
    let mut ended = over(1);
    ended.sent = None;
    ended.how = How::InItsTerminal { given: None };
    let mut state = with_a_draft(ended);
    let words = QuestionText::new("Neither of them");
    assert_eq!(here(&state), Some(words.clone()));
    assert_eq!(state.view().writing_is, WritingIs::NotSent);

    // I can go into the field and copy it, and what I do there sends nothing.
    does(&mut state, QuestionsCommand::EnterField, 0);
    assert_eq!(state.view().field, Field::HasTheKeys);
    let mut events = does(&mut state, QuestionsCommand::Submit, 1);
    events.extend(does(&mut state, QuestionsCommand::Choose(1), 1));
    let none = QuestionText::new("");
    does(&mut state, QuestionsCommand::Write(none.clone()), 2);
    assert_eq!(here(&state), Some(none), "the field stays while I type");
    does(&mut state, QuestionsCommand::Write(words.clone()), 2);
    does(&mut state, QuestionsCommand::LeaveField, 3);
    events.extend(state.handle(QuestionsInput::TimePassed, at(60)));
    assert_eq!(answers(&events), []);
    assert_eq!(here(&state), Some(words));
}

#[test]
fn what_i_typed_and_did_not_send_is_still_there_when_a_change_comes_to_nothing() {
    let words = Some(QuestionText::new("Neither of them"));
    let leaves = |state: &mut QuestionsState| {
        does(state, QuestionsCommand::LeaveChange, 9);
    };
    let writes_another = |state: &mut QuestionsState| {
        let more = QuestionText::new("Neither of them, or both");
        does(state, QuestionsCommand::Write(more), 1);
        leaves(state);
    };
    let says_the_same = |state: &mut QuestionsState| {
        does(state, QuestionsCommand::Choose(1), 1);
    };
    let takes_it_back = |state: &mut QuestionsState| {
        does(state, QuestionsCommand::Choose(2), 1);
        does(state, QuestionsCommand::TakeBack(id()), 2);
        assert_eq!(row(state).another, Another::IsWritten);
        leaves(state);
    };
    let ways: [&dyn Fn(&mut QuestionsState); 4] =
        [&leaves, &writes_another, &says_the_same, &takes_it_back];
    for (number, way) in ways.into_iter().enumerate() {
        let mut state = with_a_draft(over(1));
        assert_eq!(here(&state), words);
        does(&mut state, QuestionsCommand::Change, 0);
        assert_eq!(here(&state), words, "I can send it now");
        assert_eq!(state.view().writing_is, WritingIs::MyAnswer);
        way(&mut state);
        assert_eq!(row(&state).another, Another::Offered);
        assert_eq!(here(&state), words, "way {number}");
        let events = state.handle(QuestionsInput::TimePassed, at(60));
        assert_eq!(answers(&events), []);
    }
}

#[test]
fn what_i_typed_and_did_not_send_is_still_there_when_my_change_came_too_late() {
    let mut state = with_a_draft(over(1));
    does(&mut state, QuestionsCommand::Change, 0);
    let more = QuestionText::new("Neither of them, or both");
    does(&mut state, QuestionsCommand::Write(more), 1);
    does(&mut state, QuestionsCommand::Submit, 1);
    let events = state.handle(QuestionsInput::TimePassed, at(9));
    assert_eq!(answers(&events).len(), 1, "it left");

    // I changed it in another window before.
    let question = fixtures::id_of("a");
    let counts = Some(number(2));
    let outcome = AnswerOutcome::EndedOtherwise { counts };
    state.handle(QuestionsInput::Came { question, outcome }, at(10));
    assert_eq!(here(&state), Some(QuestionText::new("Neither of them")));
}

#[test]
fn what_i_typed_and_did_not_send_is_still_there_after_a_change_that_i_left_with_an_empty_field() {
    let mut state = with_a_draft(over(1));
    does(&mut state, QuestionsCommand::Change, 0);
    does(
        &mut state,
        QuestionsCommand::Write(QuestionText::new("")),
        1,
    );
    does(&mut state, QuestionsCommand::Show(Filter::Open), 2);
    does(&mut state, QuestionsCommand::Show(Filter::Decided), 3);

    does(&mut state, QuestionsCommand::Change, 4);
    does(&mut state, QuestionsCommand::LeaveChange, 5);
    assert_eq!(here(&state), Some(QuestionText::new("Neither of them")));
}

#[test]
fn i_come_to_the_part_that_has_my_words_and_can_go_to_the_others() {
    let mut state = at_it(over(2));
    let part = |state: &QuestionsState| state.view().writing.as_ref().map(|it| it.part);
    does(&mut state, QuestionsCommand::Change, 0);
    does(&mut state, QuestionsCommand::GoToPart(1), 0);
    let words = QuestionText::new("Neither");
    does(&mut state, QuestionsCommand::Write(words), 0);
    does(&mut state, QuestionsCommand::GoToPart(0), 0);
    does(&mut state, QuestionsCommand::Show(Filter::Open), 1);

    does(&mut state, QuestionsCommand::Show(Filter::Decided), 2);
    assert!(!row(&state).takes_an_answer());
    assert_eq!(part(&state), Some(1));
    does(&mut state, QuestionsCommand::GoToPart(0), 3);
    assert_eq!(part(&state), Some(0));
    state.handle(QuestionsInput::TimePassed, at(4));
    assert_eq!(part(&state), Some(0), "it stays where I went");
}

#[test]
fn a_change_that_is_refused_says_what_i_said() {
    let mut state = at_it(over(1));
    does(&mut state, QuestionsCommand::Change, 0);
    does(&mut state, QuestionsCommand::Choose(2), 0);
    state.handle(QuestionsInput::TimePassed, at(8));
    let refused = QuestionsInput::Came {
        question: fixtures::id_of("a"),
        outcome: AnswerOutcome::Refused {
            reason: "its session has ended".to_owned(),
        },
    };
    let events = state.handle(refused, at(9));
    let said = events.iter().find_map(|it| match it {
        QuestionsEvent::NotAnswered { reason, .. } => Some(reason.as_str()),
        _ => None,
    });
    let expected = "its session has ended. You said: “A new one”";
    assert_eq!(said, Some(expected));
}

#[test]
fn undo_brings_back_what_i_wrote_and_the_answer_of_before_counts() {
    let mut state = at_it(over(1));
    does(&mut state, QuestionsCommand::Change, 0);
    does(&mut state, QuestionsCommand::EnterField, 0);
    let words = QuestionText::new("Neither");
    does(&mut state, QuestionsCommand::Write(words.clone()), 0);
    does(&mut state, QuestionsCommand::Submit, 0);
    assert!(row(&state).mine.is_some());
    does(&mut state, QuestionsCommand::Show(Filter::Open), 1);
    let steps = state.answers_to_take_back();
    let last = steps.last().expect("it is held").question.clone();
    let take_back = QuestionsCommand::TakeBack(ItemId::Question(last));
    does(&mut state, take_back, 2);
    assert_eq!(state.view().filter, Filter::Decided);
    assert_eq!(row(&state).another, Another::IsWritten);
    let writing = state.view().writing.as_ref().and_then(|it| it.here());
    assert_eq!(writing.map(|it| &it.words), Some(&words));
    let events = state.handle(QuestionsInput::TimePassed, at(60));
    assert_eq!(answers(&events), []);
}

#[test]
fn a_question_of_several_parts_is_answered_as_a_whole_and_undo_goes_a_part_back() {
    let mut state = at_it(over(2));
    does(&mut state, QuestionsCommand::Change, 0);
    does(&mut state, QuestionsCommand::Choose(1), 0);
    let part = |state: &QuestionsState| state.view().writing.as_ref().map(|it| it.part);
    assert_eq!(part(&state), Some(1));
    let steps = state.answers_to_take_back();
    let question = steps[0].question.clone();
    does(&mut state, QuestionsCommand::TakeBackAPart(question), 0);
    assert_eq!(part(&state), Some(0));
    assert_eq!(row(&state).another, Another::IsWritten);
    does(&mut state, QuestionsCommand::Choose(1), 0);
    does(&mut state, QuestionsCommand::Choose(2), 0);
    let events = state.handle(QuestionsInput::TimePassed, at(8));
    let both = [number(1), number(2)].concat();
    assert_eq!(answers(&events), [(both.as_slice(), Some(at(-50)))]);
}

#[test]
fn change_is_offered_only_where_another_answer_reaches_the_agent_and_can_undo_the_first() {
    let offered = |over: Over, places: Vec<Place>| {
        let mut state = at_it(over);
        state.handle(sessions(places), at(0));
        row(&state).another == Another::Offered
    };
    let here = || vec![in_a_workspace()];
    assert!(offered(over(1), here()));
    assert!(!offered(over(1), vec![]), "its session is gone");
    assert!(!offered(over(1), vec![Place::Free]), "it has no mail");
    for undoing in [Undoing::Final, Undoing::Unknown] {
        let mut cannot = over(1);
        cannot.question.facts.undoing = Some(undoing);
        assert!(!offered(cannot, here()));
    }
    let mut not_from_here = over(1);
    not_from_here.how = How::InItsTerminal {
        given: Some(number(2)),
    };
    assert!(!offered(not_from_here, here()));
    let mut not_answered = over(1);
    not_answered.sent = None;
    not_answered.how = How::WentOn;
    assert!(!offered(not_answered, here()));
}

#[test]
fn what_i_write_stays_when_its_session_ends_and_later_is_not_for_it() {
    let mut state = at_it(over(1));
    does(&mut state, QuestionsCommand::Change, 0);
    does(&mut state, QuestionsCommand::Later, 0);
    assert_eq!(state.view().later, 0);
    does(&mut state, QuestionsCommand::EnterField, 0);
    state.handle(sessions(vec![]), at(1));
    assert_eq!(state.view().field, Field::HasTheKeys);
    assert_eq!(row(&state).another, Another::IsWritten);
}

#[test]
fn the_one_that_counts_is_the_answer_and_the_first_one_is_below_it() {
    let mut changed = over(1);
    let change = |reached| {
        vec![api::Change {
            sent: Sent {
                given: number(2),
                at: at(5),
            },
            reached,
        }]
    };
    changed.changes = change(api::Reached::ItsSession);
    let mut state = at_it(over(1));
    does(&mut state, QuestionsCommand::Change, 0);
    does(&mut state, QuestionsCommand::Choose(2), 0);
    state.handle(QuestionsInput::TimePassed, at(8));
    let left = StreamMessage::Change(Change {
        revision: Revision::new(2),
        change: QuestionsChange::QuestionLeft {
            over: Box::new(changed),
        },
    });
    state.handle(QuestionsInput::Said(left), at(9));
    let decided = row(&state);
    assert_eq!(decided.mine, None, "the daemon says it now");
    let RowIs::Decided(ended) = &decided.is else {
        panic!("it is over")
    };
    let answered = words::Outcome::Answered("A new one".to_owned());
    assert_eq!(words::outcome(&decided.question, ended), answered);
    let before = words::before_that(&decided.question, ended, at(0), zone());
    assert_eq!(
        before.as_deref(),
        Some("You answered first: The old one (03:45)")
    );
    assert_eq!(decided.another, Another::Offered, "and once more");
    assert_eq!(
        words::answered_as(decided, ended),
        "You changed your answer"
    );
    assert_eq!(words::is_the_one_before(ended), "its agent has this");
    let time = |ended: &komrade_hq_questions::Ended| words::answered_at(ended, zone());
    assert_eq!(time(ended), words::time(ended.changes[0].sent.at, zone()));
    let mut on_the_next_day = ended.clone();
    on_the_next_day.changes[0].sent.at += TimeDelta::days(1);
    let with_its_day = format!("3 Jan {}", time(ended));
    assert_eq!(time(&on_the_next_day), with_its_day);
    let mut not_told = ended.clone();
    not_told.changes = change(api::Reached::Nobody);
    let before = words::before_that(&decided.question, &not_told, at(0), zone());
    assert!(before.is_some_and(|it| it.contains("was not told")));
    assert_eq!(words::is_the_one_before(&not_told), "your answer before");
    not_told.changes = change(api::Reached::ItsMailbox);
    let before = words::before_that(&decided.question, &not_told, at(0), zone());
    assert!(before.is_some_and(|it| it.contains("No agent of komrade ran")));

    does(&mut state, QuestionsCommand::Change, 20);
    does(&mut state, QuestionsCommand::Choose(1), 20);
    let changed = row(&state);
    let mine = changed.mine.as_ref();
    assert!(mine.is_some_and(|it| matches!(it.is, AnswerIs::Held(_))));
    let RowIs::Decided(ended) = &changed.is else {
        panic!("it is over")
    };
    let says = words::answered_as(changed, ended);
    assert_eq!(says, "Your answer before", "it is no time of this one");
    let events = state.handle(QuestionsInput::TimePassed, at(28));
    assert_eq!(answers(&events), [(number(1).as_slice(), Some(at(5)))]);
}

#[test]
fn an_answer_that_had_not_left_is_said_to_be_lost_with_its_question() {
    let mut state = at_it(over(1));
    does(&mut state, QuestionsCommand::Change, 0);
    does(&mut state, QuestionsCommand::Choose(2), 1);
    let deleted = StreamMessage::Change(Change {
        revision: Revision::new(9),
        change: QuestionsChange::QuestionDeleted {
            id: fixtures::id_of("a"),
        },
    });

    let events = state.handle(QuestionsInput::Said(deleted), at(2));

    let question = fixtures::id_of("a");
    let says = QuestionsEvent::WentWithItsQuestion { question };
    assert!(events.contains(&says), "{events:?}");
    let later = state.handle(QuestionsInput::TimePassed, at(20));
    assert_eq!(answers(&later), []);
}

#[test]
fn a_question_that_is_being_deleted_takes_no_other_answer() {
    let mut state = at_it(over(1));
    does(&mut state, QuestionsCommand::Delete, 1);
    does(&mut state, QuestionsCommand::DeleteForGood, 2);
    assert_eq!(row(&state).deletion, Deletion::OnItsWay);

    assert_eq!(row(&state).another, Another::NotOffered);
    does(&mut state, QuestionsCommand::Change, 3);
    assert!(!row(&state).takes_an_answer());
}
