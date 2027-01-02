//! The code that a question is about, which is read once I am at one that is over.

use komrade_control_api::{Change, Revision, StreamMessage};
use komrade_hq_questions::{
    COMES_IN, CodeIs, CodeSaid, CodeShows, Filter, ItemId, LogSaid, QuestionId, QuestionsCommand,
    QuestionsEvent, QuestionsInput, QuestionsMessage, QuestionsState, Shown, Sideways, fixtures,
};
use komrade_hq_shell::{Focus, Timestamp};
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

#[test]
fn a_late_failure_of_one_question_leaves_what_is_said_of_another() {
    let mut state = at_decided();
    let (read, other) = (ReadLog::default(), fixtures::id_of("other"));
    let LogSaid::Page(mut page) = fixtures::log_at(NOW, &read) else {
        panic!("the fixture has a page")
    };
    let mut like_it = page.questions[0].clone();
    assert_eq!(like_it.question.id, missed());
    like_it.question.id = other.clone();
    page.questions.insert(1, like_it);
    // A second look at the log is asked for as I come back to it.
    does(&mut state, QuestionsCommand::Show(Filter::Open));
    does(&mut state, QuestionsCommand::Show(Filter::Decided));
    let said_page = LogSaid::Page(page);
    state.handle(
        QuestionsInput::LogRead {
            read,
            said: said_page,
        },
        NOW,
    );

    assert_eq!(goes_to(&mut state, "missed"), Some(missed()));
    assert_eq!(goes_to(&mut state, "other"), Some(other.clone()));
    let not_read = |reason: &str| CodeSaid::NotRead {
        reason: reason.to_owned(),
    };
    let of_other = QuestionsInput::CodeRead {
        question: other,
        said: not_read("the row is damaged"),
    };
    state.handle(of_other, NOW);
    assert_eq!(said(&mut state, not_read("no daemon answers")), None);
    let reason = "the row is damaged".to_owned();
    assert_eq!(state.view().code_is, CodeIs::NotRead { reason });
}

#[test]
fn what_was_not_read_while_i_was_elsewhere_is_tried_again_at_once_when_i_come_back() {
    let not_read = || CodeSaid::NotRead {
        reason: "the disk does not answer".to_owned(),
    };
    let mut state = at_decided();
    goes_to(&mut state, "missed");
    goes_to(&mut state, "format");
    assert_eq!(said(&mut state, not_read()), None, "I am not at it");
    assert_eq!(goes_to(&mut state, "missed"), Some(missed()));
    assert_eq!(state.view().code_is, CodeIs::OnTheWay);

    said(&mut state, not_read());
    assert_eq!(does(&mut state, QuestionsCommand::ShowTable), None);
    let back = does(&mut state, QuestionsCommand::GoOn);
    assert_eq!(back, Some(missed()), "from the table as well");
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

fn shows(state: &QuestionsState) -> CodeShows {
    state.selected().expect("I am at one").code_shows
}

/// The questions that are open, at the one with this name.
fn at_an_open_one(name: &str) -> QuestionsState {
    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(NOW), NOW);
    state.handle(QuestionsInput::Open(fixtures::open_at(NOW)), NOW);
    state.handle(QuestionsInput::Shown(Shown::List), NOW);
    goes_to(&mut state, name);
    state
}

#[test]
fn all_of_the_code_opens_for_its_question_alone_and_closes_again() {
    let mut state = at_an_open_one("backup");
    assert_eq!(
        state.command_for("space", Focus::Tab),
        Some(QuestionsCommand::ToggleCode)
    );
    assert_eq!(shows(&state), CodeShows::FirstLines);
    does(&mut state, QuestionsCommand::ToggleCode);
    assert_eq!(shows(&state), CodeShows::All);
    goes_to(&mut state, "login");
    does(&mut state, QuestionsCommand::ToggleCode);
    assert_eq!(shows(&state), CodeShows::FirstLines, "it has no code");
    goes_to(&mut state, "backup");
    assert_eq!(shows(&state), CodeShows::All);
    does(&mut state, QuestionsCommand::ToggleCode);
    assert_eq!(shows(&state), CodeShows::FirstLines);
}

#[test]
fn no_click_answers_for_a_moment_after_the_code_opened() {
    let mut state = at_an_open_one("backup");
    let later = NOW + COMES_IN * 10;
    state.handle(QuestionsInput::Command(QuestionsCommand::ToggleCode), later);
    let choose = || QuestionsInput::Command(QuestionsCommand::Choose(1));
    state.handle(choose(), later);
    assert!(state.view().answered_last.is_none());
    state.handle(choose(), later + COMES_IN);
    assert!(state.view().answered_last.is_some());
}

#[test]
fn only_code_scrolls_sideways() {
    let scrolls = |name| {
        let command = QuestionsCommand::ScrollCode(Sideways::Right);
        let events = at_an_open_one(name).handle(QuestionsInput::Command(command), NOW);
        events.contains(&QuestionsEvent::CodeScrolled(Sideways::Right))
    };
    assert_eq!((scrolls("backup"), scrolls("login")), (true, false));
}

#[test]
fn of_16_lines_each_piece_shows_some_and_then_all_of_them() {
    let mut state = at_an_open_one("backup");
    let show = |state: &QuestionsState| {
        let row = state.selected().expect("I am at one");
        row.lines_that_show(&state.view().code_is)
    };
    assert_eq!(show(&state), [14, 2]);
    does(&mut state, QuestionsCommand::ToggleCode);
    let all = show(&state);
    assert_eq!(all.iter().sum::<usize>(), lines_of(&state));

    // One whose lines are on their way has their room, and none when they do not come.
    let mut state = at_decided();
    goes_to(&mut state, "missed");
    assert_eq!(show(&state), [14, 2]);
    does(&mut state, QuestionsCommand::ToggleCode);
    assert_eq!(show(&state), all);
    let reason = "the disk does not answer".to_owned();
    said(&mut state, CodeSaid::NotRead { reason });
    assert_eq!(show(&state), [0, 0]);
}
