//! The code that a question is about, which is read once I am at one that is over.

use komrade_control_api::{Change, Revision, StreamMessage};
use komrade_hq_questions::{
    CodeIs, CodeSaid, Filter, ItemId, QuestionId, QuestionsCommand, QuestionsEvent, QuestionsInput,
    QuestionsMessage, QuestionsState, Shown, fixtures,
};
use komrade_hq_shell::Timestamp;
use komrade_questions_api::{
    CodeLines, How, Keeping, OpenQuestions, Over, QuestionsChange, ReadLog,
};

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
    assert_eq!(state.view().code_is, CodeIs::NotAsked);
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

/// What the daemon tells once the open question `name` ended: how many lines its code has, and none of them.
fn ended(told: &OpenQuestions, name: &str) -> QuestionsMessage {
    let id = fixtures::id_of(name);
    let mut questions = told.questions.iter().map(|it| it.question.clone());
    let mut question = questions.find(|it| it.id == id).expect("it is open");
    for piece in &mut question.code {
        if let CodeLines::Here { text, .. } = &piece.lines {
            piece.lines = CodeLines::LeftOut { count: text.len() };
        }
    }
    let over = Box::new(Over {
        question,
        sent: None,
        how: How::WentOn,
        at: NOW,
        changes: vec![],
    });
    StreamMessage::Change(Change {
        revision: Revision::new(2),
        change: QuestionsChange::QuestionLeft { over },
    })
}

#[test]
fn the_lines_of_a_question_that_ends_while_i_am_at_it_stay_and_are_not_read_again() {
    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(NOW), NOW);
    let StreamMessage::Snapshot(mut told) = fixtures::not_kept(NOW) else {
        panic!("the first message is all of it")
    };
    told.state.keeping = Keeping::Kept;
    let left = ended(&told.state, "backup");
    state.handle(QuestionsInput::Said(StreamMessage::Snapshot(told)), NOW);
    state.handle(QuestionsInput::Shown(Shown::List), NOW);
    goes_to(&mut state, "backup");
    let before = lines_of(&state);
    assert!(before > 0);

    assert_eq!(reads(&state.handle(QuestionsInput::Said(left), NOW)), None);
    assert_eq!(state.view().code_is, CodeIs::Here);
    assert_eq!(lines_of(&state), before);

    does(&mut state, QuestionsCommand::Show(Filter::Decided));
    let read = ReadLog::default();
    let said = fixtures::log_at(NOW, &read);
    state.handle(QuestionsInput::LogRead { read, said }, NOW);
    assert_eq!(goes_to(&mut state, "backup"), None, "nothing is read again");
    assert_eq!(state.view().code_is, CodeIs::Here);
    assert_eq!(lines_of(&state), before);
}
