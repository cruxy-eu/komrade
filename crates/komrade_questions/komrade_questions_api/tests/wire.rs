//! The JSON of the questions on the control plane, fixed.

use komrade_control_api::{AnyOperation, Operation, OperationRequest};
use komrade_kernel::{QuestionId, QuestionKey};
use komrade_questions_api::{
    Answer, AnswerError, AnsweredWhere, Ask, AskError, Asked, Asker, Choice, DialogEnded,
    DialogOpened, EndedWith, How, InTerminal, OpenQuestion, OpenQuestions, Opened, Over, Part,
    PartGiven, Pick, Question, QuestionText, QuestionsChange, QuestionsOperation, Sent, Speaker,
    StandsStillOn, Terminals, Timestamp, WaitForAnswer, Waited,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const AT: &str = "2026-12-29T13:58:02Z";

fn at() -> Timestamp {
    AT.parse().expect("a moment")
}

/// `q-4k2m9x7a` in full.
const KEY: &str = "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8";

fn key() -> QuestionKey {
    KEY.parse().expect("a key")
}

fn id() -> QuestionId {
    key().id()
}

fn text(text: &str) -> QuestionText {
    QuestionText::new(text)
}

/// Fails unless `value` is written as `json`, and `json` is read as `value`.
#[track_caller]
fn is_written_as<T>(value: &T, json: &Value)
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    assert_eq!(&serde_json::to_value(value).expect("written"), json);
    let read: T = serde_json::from_value(json.clone()).expect("read");
    assert_eq!(&read, value);
}

/// Fails unless `operation` is written as `json`, and a server reads it as `expected`.
#[track_caller]
fn is_asked_as<O: Operation + Serialize>(
    operation: &O,
    expected: &QuestionsOperation,
    json: &Value,
) {
    let written = serde_json::to_value(OperationRequest::new(operation)).expect("written");
    assert_eq!(&written, json);
    let read: QuestionsOperation = serde_json::from_value(json.clone()).expect("read");
    assert_eq!(&read, expected);
}

fn part() -> Part {
    Part {
        text: text("Which colour?"),
        title: Some(text("Colour")),
        choices: vec![
            Choice {
                answer: text("Red"),
                leads_to: Some(text("It stands out.")),
            },
            Choice {
                answer: text("Blue"),
                leads_to: None,
            },
        ],
        recommends: Some(1),
        pick: Pick::One,
        is_cut: false,
    }
}

fn part_as_json() -> Value {
    json!({
        "text": "Which colour?",
        "title": "Colour",
        "choices": [{ "answer": "Red", "leads_to": "It stands out." }, { "answer": "Blue" }],
        "recommends": 1,
        "pick": "one",
    })
}

fn speaker() -> Speaker {
    Speaker {
        run: "0c7e55aa".to_owned(),
        process: Some(4711),
        helper: Some("a7".to_owned()),
        prompt: Some("7c41e0b2".to_owned()),
        order: 814,
    }
}

fn speaker_as_json() -> Value {
    json!({ "run": "0c7e55aa", "process": 4711, "helper": "a7", "prompt": "7c41e0b2", "order": 814 })
}

fn blue() -> Vec<PartGiven> {
    vec![PartGiven {
        answers: [2].into(),
        words: None,
    }]
}

fn question() -> Question {
    Question {
        id: id(),
        key: key(),
        asker: Asker {
            session: "a1b2c3d4".into(),
            address: Some("claude@kp/api".parse().expect("an address")),
            helper: None,
        },
        asked: Asked::Choice {
            parts: vec![part()],
        },
        asked_at: at(),
    }
}

fn question_as_json() -> Value {
    json!({
        "id": "q-4k2m9x7a",
        "key": KEY,
        "asker": { "session": "a1b2c3d4", "address": "claude@kp/api" },
        "asked": { "kind": "choice", "parts": [part_as_json()] },
        "asked_at": AT,
    })
}

/// `question` with these keys next to its own.
fn with(more: &Value) -> Value {
    let mut json = question_as_json();
    for (key, value) in more.as_object().expect("keys") {
        json[key] = value.clone();
    }
    json
}

#[test]
fn what_a_session_asks_for() {
    let ask = Ask {
        key: key(),
        speaker: speaker(),
        asked: Asked::Choice {
            parts: vec![part()],
        },
        asked_at: at(),
        answered: AnsweredWhere::Here,
    };
    let json = json!({
        "operation": "ask",
        "key": KEY,
        "speaker": speaker_as_json(),
        "asked": { "kind": "choice", "parts": [part_as_json()] },
        "asked_at": AT,
        "answered": "here",
    });
    is_asked_as(&ask, &QuestionsOperation::Ask(ask.clone()), &json);

    let wait = WaitForAnswer { key: key() };
    let json = json!({ "operation": "wait-for-answer", "key": KEY });
    is_asked_as(
        &wait,
        &QuestionsOperation::WaitForAnswer(wait.clone()),
        &json,
    );

    let opened = DialogOpened {
        speaker: speaker(),
        parts: vec![part()],
    };
    let json = json!({
        "operation": "dialog-opened",
        "speaker": speaker_as_json(),
        "parts": [part_as_json()],
    });
    is_asked_as(
        &opened,
        &QuestionsOperation::DialogOpened(opened.clone()),
        &json,
    );

    let ended = DialogEnded {
        key: key(),
        speaker: speaker(),
        ended: EndedWith::Answer { given: blue() },
    };
    let json = json!({
        "operation": "dialog-ended",
        "key": KEY,
        "speaker": speaker_as_json(),
        "ended": { "with": "answer", "given": [{ "answers": [2] }] },
    });
    is_asked_as(
        &ended,
        &QuestionsOperation::DialogEnded(ended.clone()),
        &json,
    );
    let question = Some(key());
    is_written_as(&Opened { question }, &json!({ "question": KEY }));
    is_written_as(&Opened { question: None }, &json!({}));
    is_written_as(&EndedWith::Nothing, &json!({ "with": "nothing" }));
    is_written_as(&EndedWith::NotKnown, &json!({ "with": "not-known" }));
}

#[test]
fn an_answer_is_numbers_and_words_for_each_part() {
    let answer = Answer {
        id: id(),
        given: vec![
            PartGiven {
                answers: [2].into(),
                words: None,
            },
            PartGiven {
                answers: [1, 3].into(),
                words: Some(text("but not today")),
            },
        ],
    };
    let json = json!({
        "operation": "answer",
        "id": "q-4k2m9x7a",
        "given": [{ "answers": [2] }, { "answers": [1, 3], "words": "but not today" }],
    });
    is_asked_as(&answer, &QuestionsOperation::Answer(answer.clone()), &json);
}

#[test]
fn every_operation_is_one_that_a_server_reads() {
    let names = [
        "ask",
        "wait-for-answer",
        "dialog-opened",
        "dialog-ended",
        "answer",
    ];
    assert_eq!(QuestionsOperation::NAMES, names);
}

#[test]
fn what_whoever_waits_is_told() {
    let answered = Waited::Answered { given: blue() };
    is_written_as(
        &answered,
        &json!({ "is": "answered", "given": [{ "answers": [2] }] }),
    );
    is_written_as(&Waited::Over, &json!({ "is": "over" }));
    is_written_as(&Waited::Open, &json!({ "is": "open" }));
    is_written_as(&Waited::NotKnown, &json!({ "is": "not-known" }));
}

#[test]
fn why_an_answer_is_refused() {
    let id = id();
    for (error, json) in [
        (AnswerError::NotYours, json!({ "error": "not-yours" })),
        (
            AnswerError::Answered {
                id: id.clone(),
                given: blue(),
            },
            json!({ "error": "answered", "id": "q-4k2m9x7a", "given": [{ "answers": [2] }] }),
        ),
        (
            AnswerError::Over {
                id: id.clone(),
                how: How::WentOn,
            },
            json!({ "error": "over", "id": "q-4k2m9x7a", "how": { "is": "went-on" } }),
        ),
        (
            AnswerError::InItsTerminal { id },
            json!({ "error": "in-its-terminal", "id": "q-4k2m9x7a" }),
        ),
    ] {
        is_written_as(&error, &json);
    }
}

#[test]
fn the_live_state_is_the_whole_list() {
    let sent = Sent {
        given: blue(),
        at: at(),
    };
    let sent_as_json = json!({ "given": [{ "answers": [2] }], "at": AT });
    let list = OpenQuestions {
        questions: vec![
            OpenQuestion {
                question: question(),
                sent: None,
                answered: AnsweredWhere::Here,
            },
            OpenQuestion {
                question: question(),
                sent: Some(sent.clone()),
                answered: AnsweredWhere::InItsTerminal,
            },
        ],
        in_terminals: vec![InTerminal {
            asker: Asker {
                session: "b2c3d4e5".into(),
                address: None,
                helper: Some("a7".to_owned()),
            },
            on: StandsStillOn::Permission,
            since: at(),
        }],
        terminals: Terminals::Known,
        over: vec![Over {
            question: question(),
            sent: Some(sent),
            how: How::Answered,
            at: at(),
        }],
    };
    is_written_as(
        &list,
        &json!({
            "questions": [
                with(&json!({ "answered": "here" })),
                with(&json!({ "sent": sent_as_json, "answered": "in-its-terminal" })),
            ],
            "in_terminals": [{
                "asker": { "session": "b2c3d4e5", "helper": "a7" },
                "on": "permission",
                "since": AT,
            }],
            "terminals": "known",
            "over": [with(&json!({ "sent": sent_as_json, "how": { "is": "answered" }, "at": AT }))],
        }),
    );
}

#[test]
fn a_question_that_left_is_on_the_list_no_more_and_how_it_ended_is_known() {
    let changed = |answered| QuestionsChange::QuestionChanged {
        question: Box::new(OpenQuestion {
            question: question(),
            sent: None,
            answered,
        }),
    };
    let left = |how| QuestionsChange::QuestionLeft {
        over: Box::new(Over {
            question: question(),
            sent: None,
            how,
            at: at(),
        }),
    };
    is_written_as(
        &left(How::WentOn),
        &json!({
            "change": "question-left",
            "over": with(&json!({ "how": { "is": "went-on" }, "at": AT })),
        }),
    );
    let mut list = OpenQuestions::default();
    list.apply(changed(AnsweredWhere::Here));
    list.apply(changed(AnsweredWhere::InItsTerminal));
    assert_eq!(list.questions.len(), 1);

    list.apply(left(How::WentOn));
    let ended = How::InItsTerminal {
        given: Some(blue()),
    };
    is_written_as(
        &ended,
        &json!({ "is": "in-its-terminal", "given": [{ "answers": [2] }] }),
    );
    let not_known = How::InItsTerminal { given: None };
    is_written_as(&not_known, &json!({ "is": "in-its-terminal" }));
    list.apply(left(ended.clone()));
    assert_eq!(list.questions, []);
    assert_eq!(list.over(&key()).map(|it| &it.how), Some(&ended));
    assert_eq!(list.over.len(), 1);
}

#[test]
fn a_question_that_left_takes_none_with_it_that_has_its_id() {
    let last = QuestionKey::new("q-4k2m9x7azzzzzzzzzzzzzzzzzzzzzzzz").expect("a key");
    let mut list = OpenQuestions::default();
    list.apply(QuestionsChange::QuestionChanged {
        question: Box::new(OpenQuestion {
            question: Question {
                key: last.clone(),
                ..question()
            },
            sent: None,
            answered: AnsweredWhere::Here,
        }),
    });
    list.apply(QuestionsChange::QuestionLeft {
        over: Box::new(Over {
            question: question(),
            sent: None,
            how: How::WentOn,
            at: at(),
        }),
    });
    let open = list.questions.iter().map(|it| &it.question);
    let open: Vec<_> = open.map(|it| (&it.id, &it.key)).collect();
    assert_eq!(open, [(&id(), &last)]);
    assert!(list.over(&key()).is_some() && list.over(&last).is_none());
}

#[test]
fn a_question_that_is_older_than_the_others_has_its_place_before_them() {
    let asked = |key: &str, asked_at: &str| QuestionsChange::QuestionChanged {
        question: Box::new(OpenQuestion {
            question: Question {
                key: key.parse().expect("a key"),
                asked_at: asked_at.parse().expect("a moment"),
                ..question()
            },
            sent: None,
            answered: AnsweredWhere::Here,
        }),
    };
    let mut list = OpenQuestions::default();
    list.apply(asked(KEY, "2026-12-29T13:00:00Z"));
    let older = "q-8f2k1q9zc4r7t0w3y6a9d2g5j8m1p4s7";
    list.apply(asked(older, "2026-12-29T10:00:00Z"));
    let first = list.questions.first().map(|it| it.question.key.as_str());
    assert_eq!(first, Some(older));
}

#[test]
fn what_a_later_version_says_is_read_all_the_same() {
    let read: QuestionsChange =
        serde_json::from_value(json!({ "change": "moved", "to": 1 })).unwrap();
    assert_eq!(read, QuestionsChange::Unknown);
    let read: Asked = serde_json::from_value(json!({ "kind": "plan", "text": "…" })).unwrap();
    assert_eq!(read, Asked::Unknown);
    let read: How = serde_json::from_value(json!({ "is": "taken-back", "why": "…" })).unwrap();
    assert_eq!(read, How::Unknown);
    let read: StandsStillOn = serde_json::from_value(json!("plan")).unwrap();
    assert_eq!(read, StandsStillOn::Unknown);
    let read: Waited = serde_json::from_value(json!({ "is": "later" })).unwrap();
    assert_eq!(read, Waited::Unknown);
    let read: AskError = serde_json::from_value(json!({ "error": "poor", "missing": [] })).unwrap();
    assert_eq!(read, AskError::Unknown);
}

#[test]
fn no_debug_says_what_was_asked_or_answered() {
    let said = format!("{:?}", question());
    assert!(!said.contains("colour") && !said.contains("Red"), "{said}");
}
