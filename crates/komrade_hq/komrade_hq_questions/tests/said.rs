//! What the daemon says of the questions, and what the screen makes of it.

use chrono::TimeDelta;
use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_questions::{
    AnsweredWhere, Asked, ItemId, Kind, QuestionsEvent, QuestionsInput, QuestionsMessage,
    QuestionsState, RowIs, RowView, Shown, Terminals, fixtures, words,
};
use komrade_hq_shell::Timestamp;
use komrade_kernel::SessionId;
use komrade_questions_api as api;
use komrade_questions_api::{OpenQuestions, PartGiven, QuestionText, QuestionsChange};

fn at(seconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::seconds(1_000 + seconds)
}

fn asker(session: &str) -> api::Asker {
    api::Asker {
        session: SessionId::from(session),
        address: "claude@gadgets/store".parse().ok(),
        helper: None,
    }
}

/// A question of this name with two answers, of which the second is recommended.
fn asked(name: &str, seconds: i64) -> api::OpenQuestion {
    let choice = |answer| api::Choice {
        answer: QuestionText::new(answer),
        leads_to: None,
    };
    let part = api::Part {
        text: QuestionText::new("Which colour?"),
        title: None,
        choices: vec![choice("Red"), choice("Blue")],
        background: None,
        advice: Some(api::Advice::Recommends {
            answer: 2,
            why: None,
        }),
        pick: api::Pick::One,
        is_cut: true,
    };
    api::OpenQuestion {
        question: api::Question {
            id: fixtures::id_of(name),
            asker: asker("a1b2c3d4"),
            refs: Vec::new(),
            standing: api::Standing::StandsStill,
            facts: api::Facts::default(),
            asked: api::Asked::Choice { parts: vec![part] },
            asked_at: at(seconds),
        },
        sent: None,
        answered: api::AnsweredWhere::Here,
    }
}

fn answered(name: &str, answered: api::AnsweredWhere) -> api::OpenQuestion {
    let given = PartGiven {
        answers: [1].into(),
        words: None,
    };
    api::OpenQuestion {
        sent: Some(api::Sent {
            given: vec![given],
            at: at(5),
        }),
        answered,
        ..asked(name, 0)
    }
}

fn all(questions: Vec<api::OpenQuestion>) -> OpenQuestions {
    OpenQuestions {
        questions,
        terminals: Terminals::Known,
        ..OpenQuestions::default()
    }
}

fn snapshot(state: OpenQuestions) -> QuestionsMessage {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::new(1),
        state,
    })
}

fn change(change: QuestionsChange) -> QuestionsMessage {
    StreamMessage::Change(Change {
        revision: Revision::new(2),
        change,
    })
}

/// What is said of whoever asks, two minutes later.
fn standing_of(row: &RowView) -> Option<(&'static str, String)> {
    let RowIs::Open { standing, .. } = row.is else {
        return None;
    };
    words::standing(standing, at(121))
}

/// The list in front, once the daemon said that.
fn with(state: OpenQuestions) -> QuestionsState {
    let mut questions = QuestionsState::default();
    questions.handle(QuestionsInput::Shown(Shown::List), at(0));
    questions.handle(QuestionsInput::Said(snapshot(state)), at(0));
    questions
}

#[test]
fn a_question_of_the_daemon_has_a_row_with_all_that_it_says() {
    let questions = with(all(vec![asked("later", 9), asked("first", 1)]));
    let row = &questions.view().rows[0];
    assert_eq!(row.question.id, ItemId::Question(fixtures::id_of("first")));
    assert!(row.takes_an_answer());
    let [part] = row.question.parts() else {
        panic!("it has one part")
    };
    assert_eq!(part.recommends(), Some((2, None)), "nobody says why");
    assert!(part.is_cut);
    assert_eq!(standing_of(row).unwrap().1, "2m");
}

#[test]
fn who_stands_still_in_a_terminal_has_a_row_too_and_all_are_counted() {
    let on = |session: &str, on| api::InTerminal {
        asker: asker(session),
        on,
        since: at(0),
    };
    let mut helper = on("s1", api::StandsStillOn::Permission);
    helper.asker.helper = Some("a7".to_owned());
    let in_terminals = vec![
        on("s1", api::StandsStillOn::Permission),
        helper,
        on("s2", api::StandsStillOn::Login),
        on("s3", api::StandsStillOn::Question),
        on("s4", api::StandsStillOn::Unknown),
    ];
    let state = OpenQuestions {
        in_terminals,
        ..all(vec![asked("a", 0)])
    };
    let waiting = state.waiting().total();
    let questions = with(state);
    let view = questions.view();
    assert_eq!((view.rows.len(), view.waits), (6, waiting));
    let kinds = view.rows.iter().map(|it| it.question.kind());
    let count = |kind| kinds.clone().filter(|it| *it == kind).count();
    assert_eq!(count(Kind::Permission), 2);
    assert_eq!((count(Kind::Alarm), count(Kind::SomethingElse)), (1, 2));
}

#[test]
fn a_question_that_nobody_took_my_answer_to_waits_for_me_again_in_its_terminal() {
    let mut questions = with(all(vec![answered("a", api::AnsweredWhere::Here)]));
    assert_eq!(questions.view().waits, 0);
    assert!(!questions.view().rows[0].is_open());

    let question = Box::new(answered("a", api::AnsweredWhere::InItsTerminal));
    let silent = change(QuestionsChange::QuestionChanged { question });
    let events = questions.handle(QuestionsInput::Said(silent), at(60));
    assert!(events.contains(&QuestionsEvent::Waits(1)));
    let row = &questions.view().rows[0];
    assert!(row.is_open() && !row.takes_an_answer());
}

#[test]
fn each_message_says_which_wait_and_which_i_answered() {
    let mut questions = with(all(vec![asked("a", 0)]));
    let question = Box::new(answered("b", api::AnsweredWhere::Here));
    let came = change(QuestionsChange::QuestionChanged { question });
    let events = questions.handle(QuestionsInput::Said(came), at(1));
    let heard = QuestionsEvent::Heard {
        waits: [fixtures::id_of("a")].into(),
        answered: [fixtures::id_of("b")].into(),
    };
    assert!(events.contains(&heard));
}

#[test]
fn a_question_that_ended_stays_on_its_row_and_an_answer_to_it_names_it_also_when_i_was_away() {
    for shown in [Shown::List, Shown::Away] {
        let mut questions = with(all(vec![asked("a", 0)]));
        questions.handle(QuestionsInput::Shown(shown), at(1));
        let over = Box::new(api::Over {
            question: asked("a", 0).question,
            sent: None,
            how: api::How::WentOn,
            at: at(2),
        });
        let left = change(QuestionsChange::QuestionLeft { over });
        questions.handle(QuestionsInput::Said(left), at(2));
        let rows = &questions.view().rows;
        assert!(rows.iter().all(|it| it.is == RowIs::Left));
        assert_eq!(rows.is_empty(), shown == Shown::Away);

        let given = PartGiven {
            answers: [2].into(),
            words: None,
        };
        let dropped = QuestionsInput::Dropped {
            question: fixtures::id_of("a"),
            given: vec![given],
        };
        let events = questions.handle(dropped, at(3));
        let [QuestionsEvent::NotAnswered { reason, .. }] = events.as_slice() else {
            panic!("it is told: {events:?}")
        };
        assert!(reason.contains("Blue"), "{reason}");
    }
}

#[test]
fn a_kind_that_the_app_does_not_know_is_answered_in_its_terminal() {
    let mut unknown = asked("a", 0);
    unknown.question.asked = api::Asked::Unknown;
    let questions = with(all(vec![unknown]));
    let row = &questions.view().rows[0];
    assert_eq!(row.question.asked, Asked::SomethingElse);
    let is_in_its_terminal = matches!(
        row.is,
        RowIs::Open {
            answered: AnsweredWhere::InItsTerminal,
            ..
        }
    );
    assert!(is_in_its_terminal);
}

#[test]
fn an_empty_list_says_when_it_is_not_known_of_every_agent_whether_it_waits() {
    assert_eq!(with(all(Vec::new())).view().terminals, Terminals::Known);
    let not_known = with(OpenQuestions::default());
    assert_eq!(not_known.view().terminals, Terminals::NotKnown);
}
