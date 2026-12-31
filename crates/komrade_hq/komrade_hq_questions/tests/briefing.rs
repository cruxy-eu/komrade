//! The Briefing: how I go through the questions there, by the keys and by the wheel.

use chrono::TimeDelta;
use komrade_hq_questions::{
    COMES_IN, Distance, Fingers, GOES_BACK_IN, ItemId, Motion, OpenQuestion, QuestionsCommand,
    QuestionsEvent, QuestionsInput, QuestionsState, RowIs, Sent, Shown, Side, Taller, Turn,
    fixtures,
};
use komrade_hq_shell::Timestamp;

fn at(milliseconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::milliseconds(milliseconds)
}

/// The Briefing over the questions of the fixtures, at the first one.
fn briefing() -> QuestionsState {
    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(at(0)), at(0));
    let open = fixtures::open_at(at(0));
    state.handle(QuestionsInput::Open(open), at(0));
    state.handle(QuestionsInput::Shown(Shown::Briefing), at(0));
    state
}

fn does(state: &mut QuestionsState, command: QuestionsCommand, now: i64) -> Vec<QuestionsEvent> {
    state.handle(QuestionsInput::Command(command), at(now))
}

/// Which question I am at, from 0. The silence is after the last one.
fn place(state: &QuestionsState) -> usize {
    let view = state.view();
    let mut rows = view.rows.iter();
    let at = rows.position(|it| Some(&it.question.id) == view.selected.as_ref());
    at.unwrap_or(view.rows.len())
}

fn last_place(state: &QuestionsState) -> usize {
    state.view().rows.len() - 1
}

fn turns(state: &mut QuestionsState, by: f32, fingers: Fingers, now: i64) -> Vec<QuestionsEvent> {
    let turn = Turn {
        by: Distance::of_pixels(by),
        fingers,
        question: Taller::ShowsAll,
    };
    state.handle(QuestionsInput::Turned(turn), at(now))
}

/// The fingers come down at `from`, and go on by each of these, eight milliseconds apart.
fn flick(state: &mut QuestionsState, by: &[f32], from: i64) {
    turns(state, 0., Fingers::Down, from);
    for (by, now) in by.iter().zip(1..) {
        turns(state, *by, Fingers::NotSaid, from + 8 * now);
    }
}

/// What a trackpad sends for a second after the fingers left.
fn with_a_tail(mut pushes: Vec<f32>) -> Vec<f32> {
    let tail = (0..120).map(|it| 40. * 0.96_f32.powi(it));
    pushes.extend(tail);
    pushes
}

fn answered(open: Vec<OpenQuestion>) -> Vec<OpenQuestion> {
    let sent = || {
        Some(Sent {
            given: Vec::new(),
            at: at(0),
        })
    };
    let answered = |it| OpenQuestion {
        sent: sent(),
        waits_for_me: false,
        ..it
    };
    open.into_iter().map(answered).collect()
}

#[test]
fn the_next_question_comes_from_below_and_the_one_before_from_above() {
    let mut state = briefing();
    let first = state.view().selected.clone();
    does(&mut state, QuestionsCommand::Next, 0);
    assert_eq!(place(&state), 1);
    let Motion::Comes { leaves, from, .. } = state.view().motion.clone() else {
        panic!("it comes in")
    };
    assert_eq!((leaves, from), (first, Side::Below));
    assert!(state.is_coming(at(239)));
    assert_eq!(state.wakes_at(), Some(at(0) + COMES_IN));

    state.handle(QuestionsInput::TimePassed, at(240));
    assert_eq!(state.view().motion, Motion::Still);
    assert_eq!(state.wakes_at(), None);

    does(&mut state, QuestionsCommand::Previous, 300);
    let from = |state: &QuestionsState| match state.view().motion {
        Motion::Comes { from, .. } => Some(from),
        _ => None,
    };
    assert_eq!((place(&state), from(&state)), (0, Some(Side::Above)));

    let last = state.view().rows[last_place(&state)].question.id.clone();
    does(&mut state, QuestionsCommand::GoTo(last), 600);
    assert_eq!(
        (place(&state), from(&state)),
        (last_place(&state), Some(Side::Below))
    );
}

#[test]
fn at_both_ends_it_gives_a_little_and_stays() {
    let mut state = briefing();
    does(&mut state, QuestionsCommand::Previous, 0);
    let gives = |state: &QuestionsState| match state.view().motion {
        Motion::Gives { toward, .. } => Some(toward),
        _ => None,
    };
    assert_eq!((place(&state), gives(&state)), (0, Some(Side::Above)));

    let last = state.view().rows[last_place(&state)].question.id.clone();
    does(&mut state, QuestionsCommand::GoTo(last), 300);
    does(&mut state, QuestionsCommand::Next, 600);
    assert_eq!(
        (place(&state), gives(&state)),
        (last_place(&state), Some(Side::Below))
    );
}

#[test]
fn after_the_last_one_is_the_silence_once_none_is_open() {
    let mut state = briefing();
    let open = answered(fixtures::open_at(at(0)));
    state.handle(QuestionsInput::Open(open), at(0));
    assert_eq!(place(&state), 0, "I am at it still");
    let last = state.view().rows[last_place(&state)].question.id.clone();
    does(&mut state, QuestionsCommand::GoTo(last), 300);
    does(&mut state, QuestionsCommand::Next, 600);
    assert_eq!(state.view().selected, None);
    does(&mut state, QuestionsCommand::Previous, 900);
    assert_eq!(place(&state), last_place(&state), "and back from there");

    does(&mut state, QuestionsCommand::Next, 1_200);
    let asked = does(&mut state, QuestionsCommand::GoOn, 1_500);
    assert_eq!(asked, [QuestionsEvent::Done]);
}

#[test]
fn a_question_that_comes_joins_at_the_end_and_one_that_ends_stays_and_nothing_moves() {
    let mut state = briefing();
    let mut open = fixtures::open_at(at(0));
    let many = open.len();
    let ended = state.view().selected.clone();
    open.retain(|it| Some(&it.question.id) != ended.as_ref());
    let mut came = open[0].clone();
    came.question.id = ItemId::Question(fixtures::id_of("came"));
    open.push(came);
    state.handle(QuestionsInput::Open(open), at(0));

    let view = state.view();
    assert_eq!((place(&state), view.rows.len()), (0, many + 1));
    assert_eq!(view.rows[0].is, RowIs::Left);
    assert_eq!(
        view.rows[many].question.id,
        ItemId::Question(fixtures::id_of("came"))
    );
    assert_eq!(view.motion, Motion::Still);
}

#[test]
fn one_notch_of_a_wheel_brings_one_question_and_five_quick_ones_do_too() {
    let mut state = briefing();
    turns(&mut state, 48., Fingers::NotSaid, 0);
    assert_eq!(place(&state), 1);

    let mut state = briefing();
    for notch in 0..5 {
        turns(&mut state, 48., Fingers::NotSaid, notch * 60);
    }
    assert_eq!(place(&state), 1);
    turns(&mut state, 48., Fingers::NotSaid, 700);
    assert_eq!(place(&state), 2, "it rested");
    turns(&mut state, -48., Fingers::NotSaid, 1_400);
    assert_eq!(place(&state), 1);
}

#[test]
fn a_flick_with_a_long_tail_brings_one_question_and_the_next_flick_into_it_one_more() {
    let mut state = briefing();
    flick(&mut state, &with_a_tail(vec![10., 30., 60.]), 0);
    assert_eq!(place(&state), 1);

    let mut state = briefing();
    flick(&mut state, &with_a_tail(vec![10., 30., 60.])[..50], 0);
    flick(&mut state, &with_a_tail(vec![10., 30., 60.]), 420);
    assert_eq!(place(&state), 2);
}

#[test]
fn a_new_push_into_the_tail_counts_where_nobody_says_that_fingers_came_down() {
    let mut state = briefing();
    let tail = with_a_tail(vec![60.]);
    for (by, now) in tail.iter().zip(0..60) {
        turns(&mut state, *by, Fingers::NotSaid, now * 8);
    }
    assert_eq!(place(&state), 1);
    turns(&mut state, 50., Fingers::NotSaid, 488);
    assert_eq!(place(&state), 2);
}

#[test]
fn a_slow_drag_brings_one_question_also_when_the_fingers_stop_on_the_way() {
    let mut state = briefing();
    flick(&mut state, &[1.; 50], 0);
    assert_eq!(place(&state), 1);
    flick(&mut state, &[1.; 30], 1_000);
    assert_eq!(place(&state), 1);
    // They stop for half a second, and never left.
    for more in 0..15 {
        turns(&mut state, 1., Fingers::NotSaid, 1_740 + more * 8);
    }
    assert_eq!(place(&state), 2);
}

#[test]
fn below_forty_pixels_the_question_follows_the_fingers_and_goes_back() {
    let mut state = briefing();
    flick(&mut state, &[10., 20.], 0);
    let followed = Distance::of_pixels(-18.);
    assert_eq!(state.view().motion, Motion::Follows(followed));
    assert_eq!(place(&state), 0);

    let rests = state.wakes_at().expect("it waits for more");
    state.handle(QuestionsInput::TimePassed, rests);
    let Motion::GoesBack { from, .. } = state.view().motion else {
        panic!("it goes back")
    };
    assert_eq!(from, followed);
    state.handle(QuestionsInput::TimePassed, rests + GOES_BACK_IN);
    assert_eq!(state.view().motion, Motion::Still);
}

#[test]
fn a_question_that_is_taller_than_the_window_scrolls_first_and_the_next_gesture_goes_on() {
    let mut state = briefing();
    let turn = |by: f32, fingers, question| {
        let by = Distance::of_pixels(by);
        QuestionsInput::Turned(Turn {
            by,
            fingers,
            question,
        })
    };
    let scrolled = |by: f32| [QuestionsEvent::Scrolled(Distance::of_pixels(by))];
    state.handle(turn(0., Fingers::Down, Taller::HasMore), at(0));
    let events = state.handle(turn(50., Fingers::NotSaid, Taller::HasMore), at(8));
    assert_eq!(events, scrolled(50.));
    let events = state.handle(turn(50., Fingers::NotSaid, Taller::ShowsAll), at(16));
    assert_eq!(events, scrolled(50.));
    assert_eq!(place(&state), 0, "it is the gesture that scrolled");

    flick(&mut state, &[50.], 400);
    assert_eq!(place(&state), 1);
}

#[test]
fn a_clock_that_is_set_back_does_not_hold_the_wheel() {
    let mut state = briefing();
    turns(&mut state, 50., Fingers::NotSaid, 0);
    assert_eq!(place(&state), 1);
    turns(&mut state, 50., Fingers::NotSaid, -600_000);
    assert_eq!(place(&state), 2);
}

#[test]
fn the_wheel_does_nothing_outside_the_briefing() {
    let mut state = briefing();
    state.handle(QuestionsInput::Shown(Shown::List), at(0));
    assert_eq!(turns(&mut state, 100., Fingers::NotSaid, 0), []);
    assert_eq!(place(&state), 0);
}
