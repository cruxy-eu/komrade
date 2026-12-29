//! What I answered to a question: how long it is held, when it leaves, and what becomes of it.

use std::collections::BTreeSet;

use chrono::TimeDelta;
use komrade_hq_replies::{
    ASKS_AGAIN_AFTER, AnswerCommand, AnswerIs, AnswerOutcome, Answers, AnswersEvent, AnswersInput,
    Holds, LATER_IS, LEAVES_AFTER,
};
use komrade_hq_shell::Timestamp;
use komrade_kernel::QuestionId;
use komrade_questions_api::{AnswerError, How, PartGiven, QuestionText};

fn at(seconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::seconds(100_000 + seconds)
}

fn id(name: &str) -> QuestionId {
    let id = format!("q-{name:0<32}");
    QuestionId::new(&id).unwrap()
}

fn says(words: &str) -> Vec<PartGiven> {
    vec![PartGiven {
        answers: BTreeSet::from([1]),
        words: Some(QuestionText::new(words)),
    }]
}

/// The questions `a` and `b` wait, and the daemon is heard.
fn answers() -> Answers {
    let mut answers = Answers::default();
    waits(&mut answers, &["a", "b"], 0);
    answers
}

fn waits(answers: &mut Answers, names: &[&str], now: i64) -> Vec<AnswersEvent> {
    let waits = names.iter().map(|it| id(it)).collect();
    let mut events = answers.handle(AnswersInput::Waits(waits), at(now));
    events.extend(answers.handle(AnswersInput::Heard, at(now)));
    without_changes(events)
}

fn does(answers: &mut Answers, command: AnswerCommand, now: i64) -> Vec<AnswersEvent> {
    without_changes(answers.handle(AnswersInput::Command(command), at(now)))
}

fn gives(answers: &mut Answers, name: &str, now: i64) {
    let give = AnswerCommand::Give {
        question: id(name),
        given: says("Go on"),
    };
    assert_eq!(does(answers, give, now), []);
}

fn passes(answers: &mut Answers, now: i64) -> Vec<AnswersEvent> {
    without_changes(answers.handle(AnswersInput::TimePassed, at(now)))
}

fn comes(answers: &mut Answers, name: &str, outcome: AnswerOutcome, now: i64) -> Vec<AnswersEvent> {
    let question = id(name);
    without_changes(answers.handle(AnswersInput::Came { question, outcome }, at(now)))
}

fn without_changes(events: Vec<AnswersEvent>) -> Vec<AnswersEvent> {
    let is_one = |it: &AnswersEvent| !matches!(it, AnswersEvent::Changed(_));
    events.into_iter().filter(is_one).collect()
}

fn is(answers: &Answers, name: &str) -> Option<AnswerIs> {
    answers.all().to(&id(name)).map(|it| it.is.clone())
}

fn sends(name: &str) -> AnswersEvent {
    AnswersEvent::Answer {
        question: id(name),
        given: says("Go on"),
    }
}

#[test]
fn an_answer_leaves_after_eight_seconds_and_once() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    let leaves_at = at(0) + LEAVES_AFTER;
    assert_eq!(
        is(&answers, "a"),
        Some(AnswerIs::Held(Holds::Until(leaves_at)))
    );
    assert_eq!(answers.wakes_at(), Some(at(1)), "the seconds count down");
    assert_eq!(passes(&mut answers, 7), []);
    assert_eq!(passes(&mut answers, 8), [sends("a")]);
    assert_eq!(passes(&mut answers, 9), []);
    assert_eq!(comes(&mut answers, "a", AnswerOutcome::Sent, 9), []);
    assert_eq!(is(&answers, "a"), Some(AnswerIs::Sent));
    assert_eq!(answers.wakes_at(), None);
}

#[test]
fn a_question_that_i_answered_takes_no_other_answer() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    let other = AnswerCommand::Give {
        question: id("a"),
        given: says("Stop"),
    };
    does(&mut answers, other, 1);
    let question = id("a");
    does(&mut answers, AnswerCommand::Later { question }, 1);
    assert_eq!(passes(&mut answers, 8), [sends("a")]);
}

#[test]
fn an_answer_that_lacks_a_part_is_none() {
    let mut answers = answers();
    let mut given = says("Go on");
    given.push(PartGiven::default());
    let give = AnswerCommand::Give {
        question: id("a"),
        given,
    };
    does(&mut answers, give, 0);
    assert_eq!(is(&answers, "a"), None);
}

#[test]
fn undo_takes_back_the_last_one_and_then_the_one_before() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    gives(&mut answers, "b", 1);
    for name in ["b", "a"] {
        assert_eq!(answers.all().last(), Some(&id(name)));
        let took_back = AnswersEvent::TookBack { question: id(name) };
        let events = does(&mut answers, AnswerCommand::TakeBackTheLast, 2);
        assert_eq!(events, [took_back]);
        assert_eq!(is(&answers, name), None);
    }
    assert_eq!(does(&mut answers, AnswerCommand::TakeBackTheLast, 2), []);
    assert_eq!(passes(&mut answers, 20), []);
}

#[test]
fn undo_says_that_it_is_too_late_and_takes_back_nothing_older() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    let question = id("a");
    let all_the_same = AnswerCommand::SendAllTheSame { question };
    assert_eq!(does(&mut answers, all_the_same, 1), [sends("a")]);
    let too_late = [AnswersEvent::TooLate { question: id("a") }];
    let events = does(&mut answers, AnswerCommand::TakeBackTheLast, 2);
    assert_eq!(events, too_late);

    gives(&mut answers, "b", 3);
    let question = id("b");
    does(&mut answers, AnswerCommand::TakeBack { question }, 4);
    let events = does(&mut answers, AnswerCommand::TakeBackTheLast, 5);
    assert_eq!(events, too_late);
}

#[test]
fn an_answer_to_a_question_that_ended_is_dropped_with_what_i_wrote() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    let dropped = AnswersEvent::Dropped {
        question: id("a"),
        given: says("Go on"),
    };
    assert_eq!(waits(&mut answers, &["b"], 3), [dropped]);
    assert_eq!(is(&answers, "a"), Some(AnswerIs::Dropped));
    assert_eq!(passes(&mut answers, 20), []);
}

#[test]
fn an_answer_stays_while_the_daemon_is_not_heard_and_leaves_once_it_is() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    answers.handle(AnswersInput::Away, at(1));
    assert_eq!(passes(&mut answers, 8), []);
    assert_eq!(is(&answers, "a"), Some(AnswerIs::Held(Holds::NotHeard)));
    assert_eq!(waits(&mut answers, &["a", "b"], 60), [sends("a")]);
}

#[test]
fn after_a_sleep_an_answer_waits_for_a_word_of_the_daemon_or_for_mine() {
    let asleep = || {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        assert_eq!(passes(&mut answers, 3_600), []);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Held(Holds::NotKnown)));
        answers
    };
    assert_eq!(waits(&mut asleep(), &["a"], 3_601), [sends("a")]);
    let question = id("a");
    let all_the_same = AnswerCommand::SendAllTheSame { question };
    assert_eq!(does(&mut asleep(), all_the_same, 3_601), [sends("a")]);
}

#[test]
fn a_clock_that_is_set_back_holds_an_answer_for_no_longer() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    assert_eq!(passes(&mut answers, -3_600), []);
    assert_eq!(passes(&mut answers, -3_592), [sends("a")]);
}

#[test]
fn an_answer_that_may_be_sent_goes_out_again_and_counts_once() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    passes(&mut answers, 8);
    let not_known = || AnswerOutcome::NotKnown {
        reason: "nothing came".to_owned(),
    };
    comes(&mut answers, "a", not_known(), 9);
    let again_at = at(9) + ASKS_AGAIN_AFTER;
    assert_eq!(answers.wakes_at(), Some(again_at));
    assert_eq!(passes(&mut answers, 19), [sends("a")]);
    comes(&mut answers, "a", not_known(), 20);
    assert_eq!(waits(&mut answers, &["b"], 21), [sends("a")], "it is heard");
    // The first try is what ended it.
    assert_eq!(comes(&mut answers, "a", AnswerOutcome::Over, 22), []);
    assert_eq!(is(&answers, "a"), Some(AnswerIs::Sent));
}

#[test]
fn an_answer_that_the_daemon_refuses_gives_the_question_back() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    passes(&mut answers, 8);
    let reason = || "it has two parts".to_owned();
    let refused = AnswerOutcome::Refused { reason: reason() };
    let not_sent = AnswersEvent::NotSent {
        question: id("a"),
        reason: reason(),
    };
    assert_eq!(comes(&mut answers, "a", refused, 9), [not_sent]);
    assert_eq!(is(&answers, "a"), None);
}

#[test]
fn a_question_that_waits_again_after_i_answered_takes_an_answer_again() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    passes(&mut answers, 8);
    comes(&mut answers, "a", AnswerOutcome::Sent, 9);
    waits(&mut answers, &["b"], 10);
    assert_eq!(is(&answers, "a"), Some(AnswerIs::Sent));
    // The daemon started again and does not know of it.
    waits(&mut answers, &["a", "b"], 60);
    assert_eq!(is(&answers, "a"), None);
}

#[test]
fn an_answer_to_a_question_that_ended_with_another_one_is_dropped_also_when_it_may_be_sent() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    passes(&mut answers, 8);
    let reason = "nothing came".to_owned();
    comes(&mut answers, "a", AnswerOutcome::NotKnown { reason }, 9);
    let events = comes(&mut answers, "a", AnswerOutcome::EndedOtherwise, 20);
    assert!(matches!(events[..], [AnswersEvent::Dropped { .. }]));
}

#[test]
fn what_the_daemon_says_of_an_answer_tells_mine_from_another_one() {
    let of = |error| AnswerOutcome::of(&says("Go on"), &Err(error));
    let answered = |words| AnswerError::Answered {
        id: id("a"),
        given: says(words),
    };
    let over = |how| AnswerError::Over { id: id("a"), how };
    assert_eq!(of(answered(" Go  on ")), AnswerOutcome::Sent);
    assert_eq!(of(answered("Stop")), AnswerOutcome::EndedOtherwise);
    assert_eq!(of(over(How::Answered)), AnswerOutcome::Over);
    assert_eq!(of(over(How::WentOn)), AnswerOutcome::EndedOtherwise);
    let unknown = AnswerError::NoSuchQuestion { id: id("a") };
    assert_eq!(of(unknown), AnswerOutcome::EndedOtherwise);
    let in_its_terminal = AnswerError::InItsTerminal { id: id("a") };
    assert!(matches!(of(in_its_terminal), AnswerOutcome::Refused { .. }));
}

#[test]
fn a_question_for_later_is_back_in_an_hour_or_when_i_undo_it() {
    let later = || {
        let mut answers = answers();
        let question = id("a");
        does(&mut answers, AnswerCommand::Later { question }, 0);
        answers
    };
    let mut answers = later();
    let until = at(0) + LATER_IS;
    assert_eq!(is(&answers, "a"), Some(AnswerIs::Later { until }));
    assert_eq!(answers.wakes_at(), Some(until));
    assert_eq!(passes(&mut answers, 3_599), []);
    assert!(is(&answers, "a").is_some());
    assert_eq!(passes(&mut answers, 3_600), [], "its agent is told nothing");
    assert_eq!(is(&answers, "a"), None);

    let mut answers = later();
    does(&mut answers, AnswerCommand::TakeBackTheLast, 60);
    assert_eq!(is(&answers, "a"), None);
}

#[test]
fn no_debug_says_what_i_wrote() {
    let mut answers = answers();
    gives(&mut answers, "a", 0);
    assert!(!format!("{answers:?}").contains("Go on"));
}
