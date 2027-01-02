//! Deleting a question for good, from what is decided.

use std::ops::{Deref, DerefMut};

use chrono::TimeDelta;
use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_questions::{
    Deletion, DeletionAnswer, DeletionOutcome, Filter, ItemId, LogSaid, Look, QuestionId,
    QuestionsCommand, QuestionsEvent, QuestionsInput, QuestionsState, Shown, fixtures,
};
use komrade_hq_shell::{Focus, Timestamp};
use komrade_questions_api::{LogPage, OpenQuestions, QuestionsChange, ReadLog};

fn at(seconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::seconds(1_000_000 + seconds)
}

fn log() -> LogPage {
    match fixtures::log_at(at(0), &ReadLog::default()) {
        LogSaid::Page(page) => page,
        said => panic!("the fixture has a page, and not {said:?}"),
    }
}

/// The questions of the log, the newest first.
fn all() -> Vec<QuestionId> {
    log()
        .questions
        .into_iter()
        .map(|it| it.question.id)
        .collect()
}

/// These of them, and whether older ones follow.
fn part(ids: &[QuestionId], older: Option<&QuestionId>) -> LogSaid {
    let mut questions = log().questions;
    questions.retain(|it| ids.contains(&it.question.id));
    LogSaid::Page(LogPage {
        questions,
        older: older.cloned(),
        ..LogPage::default()
    })
}

fn before(id: &QuestionId) -> ReadLog {
    ReadLog {
        before: Some(id.clone()),
    }
}

fn reads(state: &mut QuestionsState, read: ReadLog, said: LogSaid) -> Vec<QuestionsEvent> {
    state.handle(QuestionsInput::LogRead { read, said }, at(0))
}

fn does(state: &mut QuestionsState, command: QuestionsCommand) -> Vec<QuestionsEvent> {
    state.handle(QuestionsInput::Command(command), at(0))
}

/// A window, in which a second goes by before each key.
struct Desk {
    questions: QuestionsState,
    now: Timestamp,
}

impl Deref for Desk {
    type Target = QuestionsState;

    fn deref(&self) -> &QuestionsState {
        &self.questions
    }
}

impl DerefMut for Desk {
    fn deref_mut(&mut self) -> &mut QuestionsState {
        &mut self.questions
    }
}

fn presses(state: &mut Desk, key: &str) -> Vec<QuestionsEvent> {
    state.now += TimeDelta::seconds(1);
    presses_at_once(state, key)
}

fn presses_at_once(state: &mut Desk, key: &str) -> Vec<QuestionsEvent> {
    let back = state.goes_back_by(key);
    let command = state.command_for(key, Focus::Tab).or(back);
    let now = state.now;
    command.map_or_else(Vec::new, |it| {
        state.handle(QuestionsInput::Command(it), now)
    })
}

/// `Decided` in front, with nothing read yet and the daemon telling of nothing that ended.
fn at_decided() -> Desk {
    let mut state = Desk {
        questions: QuestionsState::default(),
        now: at(0),
    };
    state.handle(QuestionsInput::Shown(Shown::List), at(0));
    does(&mut state, QuestionsCommand::Show(Filter::Decided));
    state
}

/// The same, at the question `id` of the whole log.
fn at_the(id: &QuestionId) -> Desk {
    let mut state = at_decided();
    reads(&mut state, ReadLog::default(), LogSaid::Page(log()));
    does(
        &mut state,
        QuestionsCommand::GoTo(ItemId::Question(id.clone())),
    );
    state
}

fn rows(state: &QuestionsState) -> Vec<QuestionId> {
    let rows = state.view().rows.iter();
    let ids = rows.filter_map(|it| match &it.question.id {
        ItemId::Question(id) => Some(id.clone()),
        ItemId::Terminal { .. } => None,
    });
    ids.collect()
}

fn stands(state: &QuestionsState) -> Deletion {
    state.selected().expect("a question").deletion.clone()
}

fn came(
    state: &mut QuestionsState,
    question: &QuestionId,
    outcome: DeletionOutcome,
) -> Vec<QuestionsEvent> {
    let question = question.clone();
    state.handle(QuestionsInput::CameOfDeleting { question, outcome }, at(1))
}

fn is_deleted_elsewhere(state: &mut QuestionsState, id: &QuestionId) -> Vec<QuestionsEvent> {
    let deleted = StreamMessage::Change(Change {
        revision: Revision::new(2),
        change: QuestionsChange::QuestionDeleted { id: id.clone() },
    });
    state.handle(QuestionsInput::Said(deleted), at(1))
}

/// The stream begins anew, with the daemon of this `run`.
fn begins_anew(state: &mut QuestionsState, run: u64) {
    let anew = StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(run),
        revision: Revision::new(1),
        state: OpenQuestions::default(),
    });
    state.handle(QuestionsInput::Said(anew), at(5));
}

fn without(id: &QuestionId) -> Vec<QuestionId> {
    all().into_iter().filter(|it| it != id).collect()
}

#[test]
fn i_am_asked_once_and_the_key_that_asks_does_not_delete() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    assert_eq!(stands(&state), Deletion::Offered);

    for _ in 0..2 {
        assert_eq!(presses(&mut state, "backspace"), []);
        let at = DeletionAnswer::KeepIt;
        assert_eq!(stands(&state), Deletion::IsAsked { at });
    }
    assert_eq!(presses(&mut state, "escape"), []);
    assert_eq!(stands(&state), Deletion::Offered);
    assert_eq!(presses(&mut state, "enter"), []);

    presses(&mut state, "backspace");
    presses(&mut state, "tab");
    let deletes = QuestionsEvent::Deletes {
        question: id.clone(),
    };
    assert_eq!(presses(&mut state, "enter"), [deletes]);
    assert_eq!(stands(&state), Deletion::OnItsWay);
    assert_eq!(presses(&mut state, "backspace"), []);
    assert_eq!(presses(&mut state, "enter"), []);
}

#[test]
fn it_starts_on_keeping_the_question_each_time_that_it_asks() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    let keep = Deletion::IsAsked {
        at: DeletionAnswer::KeepIt,
    };

    presses(&mut state, "backspace");
    assert_eq!(presses(&mut state, "enter"), []);
    assert_eq!(stands(&state), Deletion::Offered);

    presses(&mut state, "backspace");
    presses(&mut state, "tab");
    let at = DeletionAnswer::DeleteForGood;
    assert_eq!(stands(&state), Deletion::IsAsked { at });
    presses(&mut state, "shift-tab");
    assert_eq!(stands(&state), keep);
    presses(&mut state, "tab");
    presses(&mut state, "escape");
    presses(&mut state, "backspace");
    assert_eq!(stands(&state), keep);
}

#[test]
fn nobody_is_asked_in_the_table_or_about_a_question_that_i_left() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    presses(&mut state, "backspace");
    does(&mut state, QuestionsCommand::Next);
    does(&mut state, QuestionsCommand::Previous);
    assert_eq!(stands(&state), Deletion::Offered);

    does(&mut state, QuestionsCommand::ShowTable);
    presses(&mut state, "backspace");
    assert_eq!(stands(&state), Deletion::Offered);
    assert_eq!(does(&mut state, QuestionsCommand::DeleteForGood), []);
}

#[test]
fn a_question_that_is_deleted_is_gone_and_what_was_asked_for_before_brings_nothing_back() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    presses(&mut state, "backspace");
    presses(&mut state, "tab");
    presses(&mut state, "enter");
    // Asked for before it was deleted.
    does(&mut state, QuestionsCommand::Show(Filter::Open));
    does(&mut state, QuestionsCommand::Show(Filter::Decided));

    came(&mut state, &id, DeletionOutcome::Deleted);

    assert_eq!(rows(&state), without(&id));
    assert_eq!(state.view().look, Look::Table);
    let next = ItemId::Question(all()[2].clone());
    assert_eq!(state.view().selected, Some(next));
    reads(&mut state, ReadLog::default(), LogSaid::Page(log()));
    let code = QuestionsInput::CodeRead {
        question: id.clone(),
        said: fixtures::code_of(&all()[0]),
    };
    state.handle(code, at(2));
    assert_eq!(rows(&state), without(&id));
    assert_eq!(is_deleted_elsewhere(&mut state, &id), []);
}

#[test]
fn a_question_that_was_deleted_elsewhere_leaves_this_window_too() {
    let id = all()[1].clone();
    let mut state = at_the(&id);

    is_deleted_elsewhere(&mut state, &id);

    assert_eq!(rows(&state), without(&id));
    // The one that I am at stays.
    let first = all()[0].clone();
    does(
        &mut state,
        QuestionsCommand::GoTo(ItemId::Question(first.clone())),
    );
    is_deleted_elsewhere(&mut state, &all()[2]);
    assert_eq!(state.view().selected, Some(ItemId::Question(first)));
    assert_eq!(state.view().look, Look::WithTheQuestion);
}

#[test]
fn a_question_that_was_not_deleted_says_why_and_can_be_deleted_again() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    presses(&mut state, "backspace");
    presses(&mut state, "tab");
    presses(&mut state, "enter");
    let failed = DeletionOutcome::NotDeleted {
        reason: "no daemon answers".to_owned(),
    };

    came(&mut state, &id, failed.clone());

    let reason = "no daemon answers".to_owned();
    assert_eq!(stands(&state), Deletion::NotDeleted { reason });
    presses(&mut state, "backspace");
    presses(&mut state, "tab");
    assert_eq!(presses(&mut state, "enter").len(), 1);
}

#[test]
fn when_the_request_fails_for_a_question_that_left_the_list_that_is_said() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    presses(&mut state, "backspace");
    presses(&mut state, "tab");
    presses(&mut state, "enter");
    // The daemon takes it off the list before the archive does it.
    is_deleted_elsewhere(&mut state, &id);
    let reason = "no daemon answers".to_owned();
    let failed = DeletionOutcome::NotDeleted {
        reason: reason.clone(),
    };

    let question = id.clone();
    let says = QuestionsEvent::MayBeInTheArchive { question, reason };
    assert_eq!(came(&mut state, &id, failed), [says]);
    assert_eq!(rows(&state), without(&id));
}

#[test]
fn a_question_that_the_next_daemon_has_again_is_shown_again() {
    let all = all();
    let mut state = at_decided();
    begins_anew(&mut state, 1);
    reads(&mut state, ReadLog::default(), LogSaid::Page(log()));
    is_deleted_elsewhere(&mut state, &all[1]);
    does(&mut state, QuestionsCommand::Show(Filter::Open));
    does(&mut state, QuestionsCommand::Show(Filter::Decided));

    begins_anew(&mut state, 2);

    // Asked for before, so it is the page of the daemon that is gone.
    let again = QuestionsEvent::LogAsked(ReadLog::default());
    let old = part(&without(&all[1]), None);
    assert_eq!(reads(&mut state, ReadLog::default(), old), [again]);
    reads(&mut state, ReadLog::default(), LogSaid::Page(log()));
    assert_eq!(rows(&state), all);
}

#[test]
fn one_that_is_back_in_an_older_part_has_its_place_there() {
    let all = all();
    let mut state = at_decided();
    begins_anew(&mut state, 1);
    let first = || part(&all[..1], Some(&all[0]));
    // The stream began while the first part was on its way, so it is read once more.
    reads(&mut state, ReadLog::default(), first());
    reads(&mut state, ReadLog::default(), first());
    does(&mut state, QuestionsCommand::ShowOlder);
    reads(&mut state, before(&all[0]), part(&all[1..], None));
    is_deleted_elsewhere(&mut state, &all[1]);

    begins_anew(&mut state, 2);
    reads(&mut state, ReadLog::default(), first());
    reads(&mut state, before(&all[0]), part(&all[1..], None));

    assert_eq!(rows(&state), all);
}

#[test]
fn a_part_of_which_nothing_can_be_read_takes_out_nothing() {
    let all = all();
    let mut state = at_decided();
    begins_anew(&mut state, 1);
    let first = || part(&all[..1], Some(&all[0]));
    // The stream began while the first part was on its way, so it is read once more.
    reads(&mut state, ReadLog::default(), first());
    reads(&mut state, ReadLog::default(), first());
    does(&mut state, QuestionsCommand::ShowOlder);
    reads(&mut state, before(&all[0]), part(&all[1..], None));

    begins_anew(&mut state, 1);
    reads(&mut state, ReadLog::default(), first());
    reads(&mut state, before(&all[0]), part(&[], Some(&all[1])));

    assert_eq!(rows(&state), all);
}

#[test]
fn a_key_that_i_press_twice_does_not_agree() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    let asked = |at| Deletion::IsAsked { at };
    let (keep, delete) = (DeletionAnswer::KeepIt, DeletionAnswer::DeleteForGood);

    // Both answers rest, also when I press the button.
    presses(&mut state, "backspace");
    assert_eq!(presses_at_once(&mut state, "enter"), []);
    assert_eq!(stands(&state), asked(keep));
    presses_at_once(&mut state, "tab");
    assert_eq!(presses_at_once(&mut state, "enter"), []);
    let now = state.now;
    let button = QuestionsInput::Command(QuestionsCommand::DeleteForGood);
    assert_eq!(state.handle(button, now), []);
    assert_eq!(stands(&state), asked(delete));
    assert_eq!(presses(&mut state, "enter").len(), 1);
}

#[test]
fn a_question_that_came_into_sight_just_now_is_not_asked_about() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    presses_at_once(&mut state, "backspace");
    assert_eq!(stands(&state), Deletion::Offered);
}

#[test]
fn when_the_question_in_sight_leaves_the_log_i_am_at_the_table() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    does(&mut state, QuestionsCommand::Show(Filter::Open));
    does(&mut state, QuestionsCommand::Show(Filter::Decided));
    does(
        &mut state,
        QuestionsCommand::GoTo(ItemId::Question(id.clone())),
    );
    assert_eq!(state.view().look, Look::WithTheQuestion);

    reads(&mut state, ReadLog::default(), part(&without(&id), None));

    assert_eq!(rows(&state), without(&id));
    assert_eq!(state.view().look, Look::Table);
    presses(&mut state, "backspace");
    assert_eq!(stands(&state), Deletion::Offered);
}

#[test]
fn a_visit_to_another_place_takes_back_what_i_am_asked() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    presses(&mut state, "backspace");
    state.handle(QuestionsInput::Shown(Shown::BehindAnotherPlace), at(3));
    state.handle(QuestionsInput::Shown(Shown::List), at(4));
    assert_eq!(stands(&state), Deletion::Offered);
}

#[test]
fn one_that_may_be_in_the_archive_still_is_gone_here_and_that_is_said() {
    let id = all()[1].clone();
    let mut state = at_the(&id);
    presses(&mut state, "backspace");
    presses(&mut state, "tab");
    presses(&mut state, "enter");
    let reason = "the disk is full".to_owned();
    let outcome = DeletionOutcome::MayBeInTheArchive {
        reason: reason.clone(),
    };

    let events = came(&mut state, &id, outcome);

    let question = id.clone();
    let says = QuestionsEvent::MayBeInTheArchive { question, reason };
    assert!(events.contains(&says), "{events:?}");
    assert_eq!(rows(&state), without(&id));
}

#[test]
fn the_older_ones_are_read_from_the_one_before_when_their_place_was_deleted() {
    let all = all();
    let mut state = at_decided();
    reads(
        &mut state,
        ReadLog::default(),
        part(&all[..2], Some(&all[1])),
    );

    is_deleted_elsewhere(&mut state, &all[1]);

    assert!(state.view().has_older);
    let asked = does(&mut state, QuestionsCommand::ShowOlder);
    assert_eq!(asked, [QuestionsEvent::LogAsked(before(&all[0]))]);
}

#[test]
fn when_all_that_was_read_is_deleted_the_log_is_read_again() {
    let all = all();
    let mut state = at_decided();
    reads(
        &mut state,
        ReadLog::default(),
        part(&all[..1], Some(&all[0])),
    );
    let asked = is_deleted_elsewhere(&mut state, &all[0]);
    assert!(asked.contains(&QuestionsEvent::LogAsked(ReadLog::default())));
}

#[test]
fn what_was_deleted_while_the_daemon_was_away_goes_when_its_part_is_read_again() {
    let all = all();
    let mut state = at_decided();
    reads(
        &mut state,
        ReadLog::default(),
        part(&all[..2], Some(&all[1])),
    );
    does(&mut state, QuestionsCommand::ShowOlder);
    reads(&mut state, before(&all[1]), part(&all[2..], None));
    assert_eq!(rows(&state), all);

    // The stream begins anew, and a question of the older part is gone.
    begins_anew(&mut state, 1);
    let mut left = all[2..].to_vec();
    let gone = left.remove(0);
    let first = part(&all[..2], Some(&all[1]));
    let next = reads(&mut state, ReadLog::default(), first);
    assert_eq!(next, [QuestionsEvent::LogAsked(before(&all[1]))]);
    reads(&mut state, before(&all[1]), part(&left, None));

    assert!(!rows(&state).contains(&gone));
    assert!(left.iter().all(|it| rows(&state).contains(it)));
}
