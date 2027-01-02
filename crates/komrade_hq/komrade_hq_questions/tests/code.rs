//! The code that a question is about, which is read once I am at one that is over.

use komrade_hq_questions::{
    CodeIs, CodeSaid, Filter, ItemId, QuestionId, QuestionsCommand, QuestionsEvent, QuestionsInput,
    QuestionsState, Shown, fixtures,
};
use komrade_hq_shell::Timestamp;
use komrade_questions_api::{CodeLines, ReadLog};

const NOW: Timestamp = Timestamp::UNIX_EPOCH;

fn missed() -> QuestionId {
    fixtures::id_of("missed")
}

/// The code that is asked for.
fn reads(events: &[QuestionsEvent]) -> Option<QuestionId> {
    events.iter().find_map(|it| match it {
        QuestionsEvent::CodeAsked { question } => Some(question.clone()),
        _ => None,
    })
}

fn does(state: &mut QuestionsState, command: QuestionsCommand) -> Option<QuestionId> {
    reads(&state.handle(QuestionsInput::Command(command), NOW))
}

fn said(state: &mut QuestionsState, said: CodeSaid) -> Option<QuestionId> {
    let question = missed();
    reads(&state.handle(QuestionsInput::CodeRead { question, said }, NOW))
}

fn goes_to(state: &mut QuestionsState, name: &str) -> Option<QuestionId> {
    let id = ItemId::Question(fixtures::id_of(name));
    does(state, QuestionsCommand::GoTo(id))
}

/// The table of what is decided, in which the question that was missed is the first.
fn at_decided() -> QuestionsState {
    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(NOW), NOW);
    state.handle(QuestionsInput::Shown(Shown::List), NOW);
    let events = [
        does(&mut state, QuestionsCommand::Show(Filter::Decided)),
        reads(&state.handle(
            QuestionsInput::LogRead {
                read: ReadLog::default(),
                said: fixtures::log_at(NOW, &ReadLog::default()),
            },
            NOW,
        )),
    ];
    assert_eq!(events, [None, None], "the table shows no code");
    state
}

/// How many lines are here of the question that I am at.
fn lines_of(state: &QuestionsState) -> usize {
    let question = &state.selected().expect("I am at one").question;
    let lines = question.code.iter().map(|it| match &it.lines {
        CodeLines::Here { text, .. } => text.len(),
        CodeLines::LeftOut { .. } | CodeLines::Unknown => 0,
    });
    lines.sum()
}

#[test]
fn the_lines_of_a_question_that_is_over_are_read_once_when_i_am_at_it() {
    let mut state = at_decided();
    assert_eq!(goes_to(&mut state, "missed"), Some(missed()));
    assert_eq!(state.view().code_is, CodeIs::OnTheWay);
    assert_eq!(goes_to(&mut state, "format"), None, "it has no code");
    assert_eq!(state.view().code_is, CodeIs::Here);
    assert_eq!(goes_to(&mut state, "missed"), None, "it is on the way");

    assert_eq!(said(&mut state, fixtures::code_of(&missed())), None);
    assert_eq!(state.view().code_is, CodeIs::Here);
    assert!(lines_of(&state) > 0);
    goes_to(&mut state, "format");
    assert_eq!(goes_to(&mut state, "missed"), None, "it stays here");
    assert!(lines_of(&state) > 0);
}

#[test]
fn what_was_not_read_says_why_and_is_tried_again_when_i_or_the_daemon_come_back() {
    let mut state = at_decided();
    goes_to(&mut state, "missed");
    let reason = "the disk does not answer".to_owned();
    let not_read = CodeSaid::NotRead {
        reason: reason.clone(),
    };
    assert_eq!(said(&mut state, not_read), None, "not without me");
    assert_eq!(state.view().code_is, CodeIs::NotRead { reason });
    goes_to(&mut state, "format");
    assert_eq!(goes_to(&mut state, "missed"), Some(missed()));

    let reason = "no daemon answers".to_owned();
    said(&mut state, CodeSaid::NotRead { reason });
    let begins_anew = QuestionsInput::Said(fixtures::not_kept(NOW));
    assert_eq!(reads(&state.handle(begins_anew, NOW)), Some(missed()));
}

#[test]
fn an_open_question_has_its_lines_from_the_first_moment() {
    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(NOW), NOW);
    state.handle(QuestionsInput::Open(fixtures::open_at(NOW)), NOW);
    let events = state.handle(QuestionsInput::Shown(Shown::List), NOW);
    assert_eq!(reads(&events), None);
    assert_eq!(goes_to(&mut state, "backup"), None);
    assert_eq!(state.view().code_is, CodeIs::Here);
    assert!(lines_of(&state) > 0);
}
