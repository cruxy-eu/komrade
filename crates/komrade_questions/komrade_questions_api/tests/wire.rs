//! The JSON of the questions on the control plane, fixed.

use komrade_control_api::{AnyOperation, Operation, OperationRequest};
use komrade_kernel::{CommitId, ItemNumber, QuestionId, TicketKey};
use komrade_questions_api::{
    Advice, Answer, AnswerError, Answered, AnsweredWhere, Ask, AskError, Asked, AskedCode, Asker,
    Change, Choice, CodeFrom, CodeLines, CodePiece, CodePlace, CodeShown, DeleteQuestion,
    DeleteQuestionError, DialogEnded, DialogOpened, EndedWith, Facts, FindQuestion, How,
    InTerminal, Keeping, LogPage, OneQuestion, OpenQuestion, OpenQuestions, Opened, Over, Part,
    PartGiven, Pick, Question, QuestionRef, QuestionText, QuestionsChange, QuestionsOperation,
    Reached, ReadLog, ReadLogError, ReadQuestion, ReadQuestionError, Sent, Speaker, Standing,
    StandsStillOn, Terminals, Timestamp, TookAnswer, Undoing, UnreadableQuestion, WaitForAnswer,
    Waited,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const AT: &str = "2026-12-29T13:58:02Z";

fn at() -> Timestamp {
    AT.parse().expect("a moment")
}

const ID: &str = "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8";

fn id() -> QuestionId {
    ID.parse().expect("an ID")
}

const LATER_ID: &str = "q-5m3n0y8bc9d2e6f1g4h7j3k0m5n8p2q9";

fn later_id() -> QuestionId {
    LATER_ID.parse().expect("an ID")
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
        background: None,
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
        advice: Some(Advice::Recommends {
            answer: 1,
            why: None,
        }),
        pick: Pick::One,
        is_cut: false,
    }
}

fn part_as_json() -> Value {
    json!({
        "text": "Which colour?",
        "title": "Colour",
        "choices": [{ "answer": "Red", "leads_to": "It stands out." }, { "answer": "Blue" }],
        "advice": { "is": "recommends", "answer": 1 },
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
        asker: Asker {
            session: "a1b2c3d4".into(),
            address: Some("claude@kp/api".parse().expect("an address")),
            helper: None,
        },
        standing: Standing::WorksOn,
        refs: vec![],
        asked: Asked::Choice {
            parts: vec![part()],
        },
        facts: Facts::default(),
        code: vec![],
        asked_at: at(),
    }
}

fn question_as_json() -> Value {
    json!({
        "id": ID,
        "asker": { "session": "a1b2c3d4", "address": "claude@kp/api" },
        "standing": "works-on",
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
fn what_an_agent_says_around_its_question() {
    let recommends = Advice::Recommends {
        answer: 2,
        why: Some(text("Nothing needs a port.")),
    };
    let json = json!({ "is": "recommends", "answer": 2, "why": "Nothing needs a port." });
    is_written_as(&recommends, &json);
    let nothing = Advice::Nothing {
        why: text("It is about taste."),
    };
    let json = json!({ "is": "nothing", "why": "It is about taste." });
    is_written_as(&nothing, &json);

    let facts = Facts {
        holds_up: Some(text("the release of 0.19")),
        without_an_answer: Some(text("I take `main`.")),
        undoing: Some(Undoing::Final),
    };
    let json = json!({
        "holds_up": "the release of 0.19",
        "without_an_answer": "I take `main`.",
        "undoing": "final",
    });
    is_written_as(&facts, &json);
    is_written_as(&Undoing::CanBeUndone, &json!("can-be-undone"));
    is_written_as(
        &Question {
            facts,
            ..question()
        },
        &with(&json!({ "facts": json })),
    );
}

const COMMIT: &str = "4f2c1e9a0b3d5c7e9f1a2b4c6d8e0f1a3b5c7d9e";

fn place(from: CodeFrom) -> CodePlace {
    CodePlace {
        repository: Some("github.com/acme/widgets".parse().expect("a repository")),
        path: "src/sync.rs".to_owned(),
        from,
        first: 88.try_into().expect("a number"),
    }
}

#[test]
fn a_question_has_the_code_that_it_is_about() {
    let committed = CodeFrom::Commit {
        commit: CommitId::new(COMMIT).expect("a commit"),
    };
    let here = CodePiece {
        place: place(committed.clone()),
        lines: CodeLines::Here {
            text: vec![text("fn sync() {"), text("}")],
            shown: CodeShown::AsRead,
        },
    };
    let left_out = CodePiece {
        place: CodePlace {
            repository: None,
            ..place(CodeFrom::NotCommitted)
        },
        lines: CodeLines::LeftOut { count: 33 },
    };
    let code = json!([
        {
            "repository": "github.com/acme/widgets",
            "path": "src/sync.rs",
            "from": { "is": "commit", "commit": COMMIT },
            "first": 88,
            "lines": { "are": "here", "text": ["fn sync() {", "}"], "shown": "as-read" },
        },
        {
            "path": "src/sync.rs",
            "from": { "is": "not-committed" },
            "first": 88,
            "lines": { "are": "left-out", "count": 33 },
        },
    ]);
    let question = Question {
        code: vec![here, left_out],
        ..question()
    };
    is_written_as(&question, &with(&json!({ "code": code })));
    is_written_as(&CodeShown::Cleaned, &json!("cleaned"));

    let asked = AskedCode {
        place: place(committed),
        lines: vec![text("fn sync() {"), text("}")],
    };
    let json = json!({
        "repository": "github.com/acme/widgets",
        "path": "src/sync.rs",
        "from": { "is": "commit", "commit": COMMIT },
        "first": 88,
        "lines": ["fn sync() {", "}"],
    });
    is_written_as(&asked, &json);
}

#[test]
fn what_a_later_version_says_of_code_is_read_all_the_same() {
    let later = json!({
        "path": "src/sync.rs",
        "from": { "is": "stashed", "number": 2 },
        "first": 88,
        "lines": { "are": "folded", "count": 2 },
    });
    let read: CodePiece = serde_json::from_value(later).expect("read");
    assert_eq!(read.place.from, CodeFrom::Unknown);
    assert_eq!(read.lines, CodeLines::Unknown);
    let shown: CodeShown = serde_json::from_value(json!("coloured")).expect("read");
    assert_eq!(shown, CodeShown::Unknown);
}

#[test]
fn what_a_session_asks_for() {
    let ask = Ask {
        id: id(),
        speaker: speaker(),
        standing: Standing::StandsStill,
        asked: Asked::Choice {
            parts: vec![part()],
        },
        facts: Facts::default(),
        code: vec![],
        asked_at: at(),
        answered: AnsweredWhere::Here,
        ticket: None,
    };
    let json = json!({
        "operation": "ask",
        "id": ID,
        "speaker": speaker_as_json(),
        "standing": "stands-still",
        "asked": { "kind": "choice", "parts": [part_as_json()] },
        "asked_at": AT,
        "answered": "here",
    });
    is_asked_as(&ask, &QuestionsOperation::Ask(ask.clone()), &json);

    let ask = Ask {
        ticket: Some(TicketKey::new("SHOP-41").expect("a key")),
        ..ask
    };
    let mut json = json;
    json["ticket"] = json!("SHOP-41");
    is_asked_as(&ask, &QuestionsOperation::Ask(ask.clone()), &json);

    let wait = WaitForAnswer { id: id() };
    let json = json!({ "operation": "wait-for-answer", "id": ID });
    is_asked_as(
        &wait,
        &QuestionsOperation::WaitForAnswer(wait.clone()),
        &json,
    );

    let find = FindQuestion {
        typed: "q-4k2m".to_owned(),
    };
    let json = json!({ "operation": "find-question", "typed": "q-4k2m" });
    is_asked_as(
        &find,
        &QuestionsOperation::FindQuestion(find.clone()),
        &json,
    );

    let took = TookAnswer { id: id() };
    let json = json!({ "operation": "took-answer", "id": ID });
    is_asked_as(&took, &QuestionsOperation::TookAnswer(took.clone()), &json);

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
        id: id(),
        speaker: speaker(),
        at: "2026-06-25T13:58:20Z".parse().unwrap(),
        ended: EndedWith::Answer {
            reads: vec![blue()],
        },
    };
    let json = json!({
        "operation": "dialog-ended",
        "id": ID,
        "speaker": speaker_as_json(),
        "at": "2026-06-25T13:58:20Z",
        "ended": { "with": "answer", "reads": [[{ "answers": [2] }]] },
    });
    is_asked_as(
        &ended,
        &QuestionsOperation::DialogEnded(ended.clone()),
        &json,
    );
    let question = Some(id());
    is_written_as(&Opened { question }, &json!({ "question": ID }));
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
        instead_of: None,
    };
    let json = json!({
        "operation": "answer",
        "id": ID,
        "given": [{ "answers": [2] }, { "answers": [1, 3], "words": "but not today" }],
    });
    is_asked_as(&answer, &QuestionsOperation::Answer(answer.clone()), &json);
}

#[test]
fn an_answer_names_the_one_that_it_takes_the_place_of_and_both_are_told() {
    let answer = Answer {
        id: id(),
        given: blue(),
        instead_of: Some(at()),
    };
    let json = json!({
        "operation": "answer",
        "id": ID,
        "given": [{ "answers": [2] }],
        "instead_of": AT,
    });
    is_asked_as(&answer, &QuestionsOperation::Answer(answer.clone()), &json);

    let sent = Sent {
        given: blue(),
        at: at(),
    };
    let change = |reached| Change {
        sent: sent.clone(),
        reached,
    };
    let over = Over {
        question: question(),
        sent: Some(sent.clone()),
        how: How::Answered,
        at: at(),
        changes: vec![
            change(Reached::Nobody),
            change(Reached::ItsSession),
            change(Reached::ItsMailbox),
            change(Reached::NotYet),
        ],
    };
    let sent_as_json = json!({ "given": [{ "answers": [2] }], "at": AT });
    let changed_to =
        |reached| json!({ "given": [{ "answers": [2] }], "at": AT, "reached": reached });
    let json = with(&json!({
        "sent": sent_as_json,
        "how": { "is": "answered" },
        "at": AT,
        "changes": [changed_to("nobody"), changed_to("its-session"), changed_to("its-mailbox"), changed_to("not-yet")],
    }));
    let over = Box::new(over);
    is_written_as(
        &Answered::Changed { over },
        &json!({ "is": "changed", "over": json }),
    );
    let open = OpenQuestion {
        question: question(),
        sent: Some(sent.clone()),
        answered: AnsweredWhere::Here,
    };
    let json = with(&json!({ "sent": sent_as_json, "answered": "here" }));
    is_written_as(
        &Answered::Open {
            question: Box::new(open),
        },
        &json!({ "is": "open", "question": json }),
    );
    for (error, json) in [
        (
            AnswerError::NotTheLast {
                id: id(),
                last: Some(sent),
            },
            json!({ "error": "not-the-last", "id": ID, "last": sent_as_json }),
        ),
        (
            AnswerError::Final { id: id() },
            json!({ "error": "final", "id": ID }),
        ),
        (
            AnswerError::SessionEnded { id: id() },
            json!({ "error": "session-ended", "id": ID }),
        ),
        (
            AnswerError::NoMailbox { id: id() },
            json!({ "error": "no-mailbox", "id": ID }),
        ),
        (
            AnswerError::NotRead {
                id: id(),
                reason: "the disk is full".to_owned(),
            },
            json!({ "error": "not-read", "id": ID, "reason": "the disk is full" }),
        ),
    ] {
        is_written_as(&error, &json);
    }
}

#[test]
fn every_operation_is_one_that_a_server_reads() {
    let names = [
        "ask",
        "wait-for-answer",
        "took-answer",
        "find-question",
        "dialog-opened",
        "dialog-ended",
        "answer",
        "read-log",
        "read-question",
        "delete-question",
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
    is_written_as(
        &Waited::UnknownQuestion,
        &json!({ "is": "unknown-question" }),
    );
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
            json!({ "error": "answered", "id": ID, "given": [{ "answers": [2] }] }),
        ),
        (
            AnswerError::Over {
                id: id.clone(),
                how: How::WentOn,
            },
            json!({ "error": "over", "id": ID, "how": { "is": "went-on" } }),
        ),
        (
            AnswerError::InItsTerminal { id },
            json!({ "error": "in-its-terminal", "id": ID }),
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
        unreadable: vec![later_id()],
        in_terminals: vec![InTerminal {
            asker: Asker {
                session: "b2c3d4e5".into(),
                address: None,
                helper: Some("a7".to_owned()),
            },
            on: StandsStillOn::Permission,
            wants: Some(QuestionText::new("cargo test")),
            since: at(),
        }],
        terminals: Terminals::Known,
        over: vec![Over {
            changes: Vec::new(),
            question: question(),
            sent: Some(sent),
            how: How::Answered,
            at: at(),
        }],
        keeping: Keeping::Kept,
    };
    is_written_as(
        &list,
        &json!({
            "questions": [
                with(&json!({ "answered": "here" })),
                with(&json!({ "sent": sent_as_json, "answered": "in-its-terminal" })),
            ],
            "unreadable": [LATER_ID],
            "in_terminals": [{
                "asker": { "session": "b2c3d4e5", "helper": "a7" },
                "on": "permission",
                "wants": "cargo test",
                "since": AT,
            }],
            "terminals": "known",
            "over": [with(&json!({ "sent": sent_as_json, "how": { "is": "answered" }, "at": AT }))],
            "keeping": { "is": "kept" },
        }),
    );
}

#[test]
fn a_question_that_could_not_be_read_can_be_once_it_is_asked_again() {
    let mut list = OpenQuestions {
        unreadable: vec![id(), later_id()],
        ..OpenQuestions::default()
    };
    let question = Box::new(OpenQuestion {
        question: question(),
        sent: None,
        answered: AnsweredWhere::Here,
    });
    list.apply(QuestionsChange::QuestionChanged { question });
    assert_eq!(list.unreadable, [later_id()]);
}

#[test]
fn that_nothing_is_kept_any_more_reaches_whoever_follows() {
    let keeping = Keeping::NotKept {
        reason: "the disk is full".to_owned(),
    };
    let change = QuestionsChange::KeepingChanged {
        keeping: keeping.clone(),
    };
    let json = json!({
        "change": "keeping-changed",
        "keeping": { "is": "not-kept", "reason": "the disk is full" },
    });
    is_written_as(&change, &json);
    let mut list = OpenQuestions::default();
    list.apply(change);
    assert_eq!(list.keeping, keeping);
}

#[test]
fn one_question_is_read_by_its_id() {
    let read = ReadQuestion { id: id() };
    is_asked_as(
        &read,
        &QuestionsOperation::ReadQuestion(read.clone()),
        &json!({ "operation": "read-question", "id": ID }),
    );
    let open = OpenQuestion {
        question: question(),
        sent: None,
        answered: AnsweredWhere::Here,
    };
    let over = Over {
        changes: Vec::new(),
        question: question(),
        sent: None,
        how: How::WentOn,
        at: at(),
    };
    let (open_as_json, over_as_json) = (json!(open), json!(over));
    for (one, json) in [
        (
            OneQuestion::Open {
                question: Box::new(open),
            },
            json!({ "is": "open", "question": open_as_json }),
        ),
        (
            OneQuestion::Over {
                over: Box::new(over),
            },
            json!({ "is": "over", "over": over_as_json }),
        ),
        (
            OneQuestion::Unreadable {
                reason: "it is damaged".to_owned(),
            },
            json!({ "is": "unreadable", "reason": "it is damaged" }),
        ),
    ] {
        is_written_as(&one, &json);
    }
    for (error, json) in [
        (ReadQuestionError::NotYours, json!({ "error": "not-yours" })),
        (
            ReadQuestionError::NoSuchQuestion { id: id() },
            json!({ "error": "no-such-question", "id": ID }),
        ),
        (
            ReadQuestionError::NotRead {
                reason: "the disk is full".to_owned(),
            },
            json!({ "error": "not-read", "reason": "the disk is full" }),
        ),
    ] {
        is_written_as(&error, &json);
    }
}

#[test]
fn a_question_is_deleted_by_its_id_and_leaves_every_list() {
    let delete = DeleteQuestion { id: id() };
    is_asked_as(
        &delete,
        &QuestionsOperation::DeleteQuestion(delete.clone()),
        &json!({ "operation": "delete-question", "id": ID }),
    );
    let reason = || "the disk is full".to_owned();
    for (error, json) in [
        (
            DeleteQuestionError::NotYours,
            json!({ "error": "not-yours" }),
        ),
        (
            DeleteQuestionError::NoSuchQuestion { id: id() },
            json!({ "error": "no-such-question", "id": ID }),
        ),
        (
            DeleteQuestionError::Open { id: id() },
            json!({ "error": "open", "id": ID }),
        ),
        (
            DeleteQuestionError::NotRead { reason: reason() },
            json!({ "error": "not-read", "reason": "the disk is full" }),
        ),
        (
            DeleteQuestionError::NotYetForGood {
                id: id(),
                reason: reason(),
            },
            json!({ "error": "not-yet-for-good", "id": ID, "reason": "the disk is full" }),
        ),
    ] {
        is_written_as(&error, &json);
    }

    let change = QuestionsChange::QuestionDeleted { id: id() };
    is_written_as(&change, &json!({ "change": "question-deleted", "id": ID }));
    let over = Over {
        changes: Vec::new(),
        question: question(),
        sent: None,
        how: How::WentOn,
        at: at(),
    };
    let mut list = OpenQuestions {
        over: vec![over],
        ..OpenQuestions::default()
    };
    list.apply(change);
    assert_eq!(list.over, []);
}

#[test]
fn the_log_is_read_in_parts_and_each_row_has_all_that_is_shown_of_it() {
    let first = ReadLog::default();
    let next = ReadLog { before: Some(id()) };
    let operation = |read: &ReadLog| QuestionsOperation::ReadLog(read.clone());
    is_asked_as(
        &first,
        &operation(&first),
        &json!({ "operation": "read-log" }),
    );
    let json = json!({ "operation": "read-log", "before": ID });
    is_asked_as(&next, &operation(&next), &json);

    let sent = Sent {
        given: blue(),
        at: at(),
    };
    let page = LogPage {
        questions: vec![Over {
            changes: Vec::new(),
            question: question(),
            sent: Some(sent),
            how: How::Answered,
            at: at(),
        }],
        unreadable: vec![UnreadableQuestion {
            id: id(),
            reason: "it is kept as no text".to_owned(),
        }],
        older: Some(id()),
        keeping: Keeping::NotKept {
            reason: "the disk is full".to_owned(),
        },
    };
    let row = with(&json!({
        "sent": { "given": [{ "answers": [2] }], "at": AT },
        "how": { "is": "answered" },
        "at": AT,
    }));
    let json = json!({
        "questions": [row],
        "unreadable": [{ "id": ID, "reason": "it is kept as no text" }],
        "older": ID,
        "keeping": { "is": "not-kept", "reason": "the disk is full" },
    });
    is_written_as(&page, &json);
    let empty = json!({ "questions": [], "unreadable": [], "keeping": { "is": "kept" } });
    is_written_as(&LogPage::default(), &empty);

    let not_in_it = ReadLogError::NotInIt { id: id() };
    is_written_as(&not_in_it, &json!({ "error": "not-in-it", "id": ID }));
    is_written_as(&ReadLogError::NotYours, &json!({ "error": "not-yours" }));
}

#[test]
fn a_question_says_what_it_refers_to_and_a_kind_that_is_not_known_costs_nothing() {
    let asked = Question {
        refs: vec![
            QuestionRef::PullRequest {
                repository: "github.com/acme/widgets".parse().expect("a repository"),
                number: ItemNumber::new(13).expect("a number"),
            },
            QuestionRef::Ticket {
                key: TicketKey::new("SHOP-41").expect("a key"),
            },
        ],
        ..question()
    };
    let refs = json!([
        { "kind": "pull-request", "repository": "github.com/acme/widgets", "number": 13 },
        { "kind": "ticket", "key": "SHOP-41" },
    ]);
    is_written_as(&asked, &with(&json!({ "refs": refs })));
    let later = with(&json!({ "refs": [{ "kind": "milestone", "name": "0.19" }] }));
    let read: Question = serde_json::from_value(later).expect("read");
    assert_eq!(read.refs, [QuestionRef::Unknown]);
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
            changes: Vec::new(),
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
    is_written_as(
        &left(How::InItsMailbox),
        &json!({
            "change": "question-left",
            "over": with(&json!({ "how": { "is": "in-its-mailbox" }, "at": AT })),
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
    is_written_as(&How::WentOn, &json!({ "is": "went-on" }));
    is_written_as(&How::NotKnown, &json!({ "is": "not-known" }));
    is_written_as(&How::AskerGone, &json!({ "is": "asker-gone" }));
    list.apply(left(ended.clone()));
    assert_eq!(list.questions, []);
    assert_eq!(list.over(&id()).map(|it| &it.how), Some(&ended));
    assert_eq!(list.over.len(), 1);
}

#[test]
fn a_question_that_is_older_than_the_others_has_its_place_before_them() {
    let asked = |id: &str, asked_at: &str| QuestionsChange::QuestionChanged {
        question: Box::new(OpenQuestion {
            question: Question {
                id: id.parse().expect("an ID"),
                asked_at: asked_at.parse().expect("a moment"),
                ..question()
            },
            sent: None,
            answered: AnsweredWhere::Here,
        }),
    };
    let mut list = OpenQuestions::default();
    list.apply(asked(ID, "2026-12-29T13:00:00Z"));
    let older = "q-8f2k1q9zc4r7t0w3y6a9d2g5j8m1p4s7";
    list.apply(asked(older, "2026-12-29T10:00:00Z"));
    let first = list.questions.first().map(|it| it.question.id.as_str());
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
    let mail = serde_json::to_value(StandsStillOn::Mail).unwrap();
    assert_eq!(mail, json!("mail"));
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
