//! The JSON of the Walkie Talkie, as another version of komrade reads and writes it.

use std::collections::BTreeSet;
use std::fmt::Debug;

use komrade_control_api::{AnyOperation, Operation, OperationRequest};
use komrade_walkie_talkie_api::{
    Advice, AgentProcess, Ask, Asks, Check, CheckError, Checked, Choice, Cut, Delivery,
    DeliveryError, DeliveryPrinted, Ended, Field, HandedMail, KeptMessage, Kind, Lacking,
    LastMessage, ListError, ListMessages, ListSafehouses, ListedMessages, ListedSafehouse,
    ListedSafehouses, MailText, Mark, MarkAs, MarkError, Message, MessageId, MessagesError,
    MessagesOf, Moment, MyMail, MyMailChange, Newest, NewestChange, NotMarked, Only, Opener,
    Reaches, Read, ReadError, ReadSafehouse, Reply, Rest, Scope, Send, SendError, SendKind, Sent,
    Since, TakeBack, TakeDelivery, Takes, Then, Timestamp, ToMark, Turn, Undoing, Unread,
    UnreadMessage, WaitForMail, Waited, Waiting, WaitsForMain, WalkieTalkieOperation, WentOn,
    WentOnWithoutMe, WorkspaceNotKnown, Writer,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[track_caller]
fn travels<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T, json: Value) {
    assert_eq!(serde_json::to_value(value).expect("written"), json);
    assert_eq!(serde_json::from_value::<T>(json).expect("read"), *value);
}

fn text(text: &str) -> MailText {
    MailText::new(text)
}

fn options() -> Vec<Choice> {
    vec![
        Choice {
            answer: text("release/0.19"),
            leads_to: Some(text("ships on Friday")),
        },
        Choice {
            answer: text("main"),
            leads_to: None,
        },
    ]
}

fn options_json() -> Value {
    json!([{ "answer": "release/0.19", "leads_to": "ships on Friday" }, { "answer": "main" }])
}

fn question() -> Send {
    Send {
        request: "r-8f2k1q9z".to_owned(),
        to: "claude@api".to_owned(),
        kind: SendKind::Question,
        subject: text("Which base?"),
        body: text("Release or main?"),
        options: options(),
        near: Some("kp/0.19/main".parse().unwrap()),
        r#in: Some("sh-7f3a9c-813".parse().unwrap()),
    }
}

fn message() -> Message {
    Message {
        id: "msg-7f3a9c-815".parse().unwrap(),
        safehouse: "sh-7f3a9c-813".parse().unwrap(),
        kind: Kind::Question,
        from: "claude@kp/0.19/api".parse().unwrap(),
        written_by: Writer::Agent,
        to: "tom".parse().unwrap(),
        in_reply_to: Some("msg-7f3a9c-813".parse().unwrap()),
        instead_of: None,
        asked_by: None,
        subject: Some(text("Which base?")),
        body: text("Release"),
        asks: Some(Box::new(Asks {
            options: options(),
            advice: Some(Advice::Recommends {
                answer: 1,
                why: text("two customers wait"),
            }),
            undoing: Some(Undoing::Final),
            holds_up: Some(text("the release")),
            as_it_is: Some(text("nobody knows")),
        })),
        sent_at: Timestamp::UNIX_EPOCH,
        cut: Some(Cut { of: 41_200 }),
    }
}

fn message_json() -> Value {
    json!({
        "id": "msg-7f3a9c-815", "safehouse": "sh-7f3a9c-813", "type": "question",
        "from": "claude@kp/0.19/api", "written_by": "agent", "to": "tom", "in_reply_to": "msg-7f3a9c-813",
        "subject": "Which base?", "body": "Release",
        "asks": {
            "options": options_json(),
            "advice": { "advises": "recommends", "answer": 1, "why": "two customers wait" },
            "undoing": "final", "holds_up": "the release", "as_it_is": "nobody knows",
        },
        "sent_at": "1970-01-01T00:00:00Z", "cut": { "of": 41_200 },
    })
}

fn safehouse(number: u64, messages: usize) -> ListedSafehouse {
    ListedSafehouse {
        id: format!("sh-7f3a9c-{number}").parse().unwrap(),
        subject: text("Which base?"),
        opened_by: Opener {
            from: "claude@kp/0.19/api".parse().unwrap(),
            written_by: Writer::Agent,
        },
        with: vec![
            "claude@kp/0.19/api".parse().unwrap(),
            "tom".parse().unwrap(),
        ],
        messages,
        unread: 1,
        open_question: Some("msg-7f3a9c-815".parse().unwrap()),
        last_at: Timestamp::UNIX_EPOCH,
        last: None,
    }
}

fn safehouse_json() -> Value {
    json!({
        "id": "sh-7f3a9c-813", "subject": "Which base?",
        "opened_by": { "from": "claude@kp/0.19/api", "written_by": "agent" }, "with": ["claude@kp/0.19/api", "tom"],
        "messages": 2, "unread": 1, "open_question": "msg-7f3a9c-815", "last_at": "1970-01-01T00:00:00Z",
    })
}

fn name(operation: &WalkieTalkieOperation) -> &'static str {
    match operation {
        WalkieTalkieOperation::Send(_) => Send::NAME,
        WalkieTalkieOperation::Ask(_) => Ask::NAME,
        WalkieTalkieOperation::TakeBack(_) => TakeBack::NAME,
        WalkieTalkieOperation::WentOn(_) => WentOn::NAME,
        WalkieTalkieOperation::Reply(_) => Reply::NAME,
        WalkieTalkieOperation::Check(_) => Check::NAME,
        WalkieTalkieOperation::WaitForMail(_) => WaitForMail::NAME,
        WalkieTalkieOperation::TakeDelivery(_) => TakeDelivery::NAME,
        WalkieTalkieOperation::DeliveryPrinted(_) => DeliveryPrinted::NAME,
        WalkieTalkieOperation::Safehouses(_) => ListSafehouses::NAME,
        WalkieTalkieOperation::Read(_) => Read::NAME,
        WalkieTalkieOperation::Messages(_) => ListMessages::NAME,
        WalkieTalkieOperation::Mark(_) => Mark::NAME,
    }
}

fn agent() -> AgentProcess {
    AgentProcess {
        run: "run-1".to_owned(),
        process: 4711,
    }
}

#[test]
fn a_delivery_leaves_out_what_there_is_not() {
    let nothing = HandedMail {
        address: "claude@kp/0.19/main".parse().unwrap(),
        messages: vec![],
        closed: vec![],
        given_before: vec![],
        unreadable: vec![],
        rest: None,
        workspace_not_known: None,
    };
    travels(
        &Delivery::Unread(Unread {
            address: "claude@kp/0.19/main".parse().unwrap(),
            messages: vec![UnreadMessage {
                id: "msg-7f3a9c-813".parse().unwrap(),
                from: "claude@kp/0.19/api".parse().unwrap(),
            }],
        }),
        json!({
            "is": "unread", "address": "claude@kp/0.19/main",
            "messages": [{ "id": "msg-7f3a9c-813", "from": "claude@kp/0.19/api" }],
        }),
    );
    travels(
        &Delivery::Mail(nothing.clone()),
        json!({ "is": "mail", "address": "claude@kp/0.19/main", "messages": [] }),
    );
    travels(
        &Delivery::Mail(HandedMail {
            messages: vec![message()],
            closed: vec!["msg-7f3a9c-815".parse().unwrap()],
            given_before: vec!["msg-7f3a9c-811".parse().unwrap()],
            unreadable: vec!["msg-7f3a9c-812".parse().unwrap()],
            rest: Some(Rest::WaitsForACheck { messages: 3 }),
            workspace_not_known: Some(WorkspaceNotKnown {
                reason: "it is torn".to_owned(),
            }),
            ..nothing
        }),
        json!({
            "is": "mail", "address": "claude@kp/0.19/main", "messages": [message_json()], "closed": ["msg-7f3a9c-815"],
            "given_before": ["msg-7f3a9c-811"],
            "unreadable": ["msg-7f3a9c-812"], "rest": { "how": "waits-for-a-check", "messages": 3 },
            "workspace_not_known": { "reason": "it is torn" },
        }),
    );
    travels(
        &Rest::ComesNext { messages: 2 },
        json!({ "how": "comes-next", "messages": 2 }),
    );
    for (moment, name) in [
        (Moment::Prompt, "prompt"),
        (Moment::ToolBoundary, "tool-boundary"),
        (Moment::TurnEnd, "turn-end"),
    ] {
        travels(&moment, json!(name));
    }
}

#[test]
fn an_agent_that_is_handed_nothing_is_told_why() {
    travels(
        &DeliveryError::NotASession,
        json!({ "error": "not-a-session" }),
    );
    travels(
        &DeliveryError::NotItsAgent,
        json!({ "error": "not-its-agent" }),
    );
    travels(
        &DeliveryError::AgentNotKnown {
            reason: "it is torn".to_owned(),
        },
        json!({ "error": "agent-not-known", "reason": "it is torn" }),
    );
    travels(
        &DeliveryError::Mail {
            error: CheckError::NoAddress,
        },
        json!({ "error": "mail", "mail": { "error": "no-address" } }),
    );
}

#[test]
fn every_operation_is_its_name_and_its_keys() {
    fn request<O: Operation>(operation: &O) -> Value {
        serde_json::to_value(OperationRequest::new(operation)).expect("written")
    }
    let list = ListSafehouses {
        of: Some(MessagesOf::Typed {
            typed: "claude@api".to_owned(),
            near: None,
        }),
        only: BTreeSet::from([Only::Unread, Only::WaitsForMe]),
        most: 50,
    };
    let of_a_workspace = ListSafehouses {
        of: Some(MessagesOf::Scope(Scope::Workspace {
            address: "kp/0.19/main".parse().unwrap(),
        })),
        only: BTreeSet::new(),
        most: 50,
    };
    let every = [
        (
            request(&question()),
            json!({
                "operation": "send", "request": "r-8f2k1q9z", "to": "claude@api", "type": "question",
                "subject": "Which base?", "body": "Release or main?", "options": options_json(),
                "near": "kp/0.19/main", "in": "sh-7f3a9c-813",
            }),
        ),
        (
            request(&Ask {
                request: "r-1c77x0ab".to_owned(),
                to: Some("tom".to_owned()),
                instead_of: None,
                question: text("Which base?"),
                body: text("Release or main?"),
                r#in: Some("sh-7f3a9c-813".parse().unwrap()),
                options: options(),
                advice: Some(Advice::NoPreference {
                    why: text("both cost the same"),
                }),
                undoing: Some(Undoing::CanBeUndone),
                holds_up: Some(text("the release")),
                as_it_is: Some(text("nobody knows")),
            }),
            json!({
                "operation": "ask", "request": "r-1c77x0ab", "to": "tom", "question": "Which base?",
                "body": "Release or main?", "in": "sh-7f3a9c-813", "options": options_json(),
                "advice": { "advises": "no-preference", "why": "both cost the same" },
                "undoing": "can-be-undone", "holds_up": "the release", "as_it_is": "nobody knows",
            }),
        ),
        (
            request(&TakeBack {
                request: "r-7d02fe3a".to_owned(),
                question: "msg-7f3a9c-815".parse().unwrap(),
                because: Some(text("the test showed it")),
            }),
            json!({
                "operation": "take-back", "request": "r-7d02fe3a", "question": "msg-7f3a9c-815",
                "because": "the test showed it",
            }),
        ),
        (
            request(&WentOn {
                request: "r-c41b9d60".to_owned(),
                question: "msg-7f3a9c-815".parse().unwrap(),
                with: text("release"),
                took: Some(1),
            }),
            json!({
                "operation": "went-on", "request": "r-c41b9d60", "question": "msg-7f3a9c-815",
                "with": "release", "took": 1,
            }),
        ),
        (
            request(&Reply {
                request: "r-55e0aa21".to_owned(),
                message: "msg-7f3a9c-813".parse().unwrap(),
                body: text("On main."),
            }),
            json!({
                "operation": "reply", "request": "r-55e0aa21", "message": "msg-7f3a9c-813", "body": "On main.",
            }),
        ),
        (
            request(&Check {
                request: "r-0d4f7b12".to_owned(),
                answer_to: None,
                then: Then::MarkRead,
                characters: 24_000,
            }),
            json!({ "operation": "check", "request": "r-0d4f7b12", "then": "mark-read", "characters": 24_000 }),
        ),
        (
            request(&Check {
                request: "r-0d4f7b12".to_owned(),
                answer_to: Some("msg-7f3a9c-820".parse().unwrap()),
                then: Then::LeaveUnread,
                characters: 24_000,
            }),
            json!({
                "operation": "check", "request": "r-0d4f7b12", "answer_to": "msg-7f3a9c-820",
                "then": "leave-unread", "characters": 24_000,
            }),
        ),
        (
            request(&WaitForMail { answer_to: None }),
            json!({ "operation": "wait-for-mail" }),
        ),
        (
            request(&WaitForMail {
                answer_to: Some("msg-7f3a9c-820".parse().unwrap()),
            }),
            json!({ "operation": "wait-for-mail", "answer_to": "msg-7f3a9c-820" }),
        ),
        (
            request(&TakeDelivery {
                agent: agent(),
                turn: Turn {
                    conversation: "7c41e0b2".to_owned(),
                    prompt: "550e8400".to_owned(),
                },
                moment: Moment::ToolBoundary,
                takes: Takes::Mail,
                order: 81_230_044,
                characters: 8_000,
            }),
            json!({
                "operation": "take-delivery", "agent": { "run": "run-1", "process": 4711 },
                "turn": { "conversation": "7c41e0b2", "prompt": "550e8400" }, "moment": "tool-boundary",
                "takes": "mail", "order": 81_230_044, "characters": 8_000,
            }),
        ),
        (
            request(&DeliveryPrinted {
                agent: agent(),
                taken: 81_230_044,
                order: 81_231_502,
            }),
            json!({
                "operation": "delivery-printed", "agent": { "run": "run-1", "process": 4711 },
                "taken": 81_230_044, "order": 81_231_502,
            }),
        ),
        (
            request(&list),
            json!({
                "operation": "safehouses", "of": { "typed": "claude@api" }, "only": ["unread", "waits-for-me"],
                "most": 50,
            }),
        ),
        (
            request(&of_a_workspace),
            json!({
                "operation": "safehouses", "of": { "scope": "workspace", "address": "kp/0.19/main" }, "most": 50,
            }),
        ),
        (
            request(&Read {
                of: "813".parse().unwrap(),
            }),
            json!({ "operation": "read", "of": "813" }),
        ),
        (
            request(&ListMessages {
                of: MessagesOf::Typed {
                    typed: "claude@api".to_owned(),
                    near: Some("kp/0.19/main".parse().unwrap()),
                },
                since: Since::Last(10),
                most: 100,
            }),
            json!({
                "operation": "messages", "of": { "typed": "claude@api", "near": "kp/0.19/main" },
                "since": { "last": 10 }, "most": 100,
            }),
        ),
        (
            request(&ListMessages {
                of: MessagesOf::Scope(Scope::Everything),
                since: Since::After(871),
                most: 100,
            }),
            json!({
                "operation": "messages", "of": { "scope": "everything" }, "since": { "after": 871 }, "most": 100,
            }),
        ),
        (
            request(&Mark {
                what: ToMark::Safehouse {
                    safehouse: "sh-7f3a9c-813".parse().unwrap(),
                    up_to: 815,
                },
                r#as: MarkAs::Read,
            }),
            json!({ "operation": "mark", "safehouse": "sh-7f3a9c-813", "up_to": 815, "as": "read" }),
        ),
        (
            request(&Mark {
                what: ToMark::Messages {
                    messages: vec!["msg-7f3a9c-819".parse().unwrap()],
                },
                r#as: MarkAs::Read,
            }),
            json!({ "operation": "mark", "messages": ["msg-7f3a9c-819"], "as": "read" }),
        ),
    ];

    let mut names = BTreeSet::new();
    for (written, json) in every {
        assert_eq!(written, json);
        let read: WalkieTalkieOperation = serde_json::from_value(written).expect("read");
        assert_eq!(json["operation"], name(&read));
        names.insert(name(&read));
    }
    assert_eq!(
        names,
        WalkieTalkieOperation::NAMES.iter().copied().collect()
    );
}

#[test]
fn a_scope_travels_as_json_and_as_the_query_of_its_stream() {
    let every = [
        (
            Scope::Everything,
            json!({ "scope": "everything" }),
            "scope=everything",
        ),
        (Scope::Mine, json!({ "scope": "mine" }), "scope=mine"),
        (
            Scope::Session {
                id: "12345678".into(),
            },
            json!({ "scope": "session", "id": "12345678" }),
            "scope=session&id=12345678",
        ),
        (
            Scope::Workspace {
                address: "kp/0.19/main".parse().unwrap(),
            },
            json!({ "scope": "workspace", "address": "kp/0.19/main" }),
            "scope=workspace&address=kp%2F0.19%2Fmain",
        ),
        (
            Scope::Address {
                address: "claude@kp/api".parse().unwrap(),
            },
            json!({ "scope": "address", "address": "claude@kp/api" }),
            "scope=address&address=claude%40kp%2Fapi",
        ),
        (
            Scope::Safehouse {
                id: "sh-7f3a9c-813".parse().unwrap(),
            },
            json!({ "scope": "safehouse", "id": "sh-7f3a9c-813" }),
            "scope=safehouse&id=sh-7f3a9c-813",
        ),
    ];
    for (scope, json, query) in every {
        travels(&scope, json);
        assert_eq!(serde_urlencoded::to_string(&scope).expect("written"), query);
        let read: Scope = serde_urlencoded::from_str(query).expect("read");
        assert_eq!(read, scope);
    }
}

#[test]
fn messages_say_where_they_are_and_a_damaged_one_says_nothing_else() {
    travels(
        &ListedMessages {
            scope: Scope::Everything,
            address: None,
            after: 813,
            messages: vec![
                KeptMessage {
                    position: 814,
                    message: None,
                },
                KeptMessage {
                    position: 815,
                    message: Some(message()),
                },
            ],
            left: 2,
            newest: Some(819),
        },
        json!({
            "scope": { "scope": "everything" }, "after": 813, "left": 2, "newest": 819,
            "messages": [{ "position": 814 }, { "position": 815, "message": message_json() }],
        }),
    );
    travels(&MessagesError::NotYours, json!({ "error": "not-yours" }));
    travels(
        &Newest {
            position: Some(905),
        },
        json!({ "position": 905 }),
    );
    travels(&Newest { position: None }, json!({}));
    travels(
        &NewestChange::Newest { position: 905 },
        json!({ "change": "newest", "position": 905 }),
    );
}

#[test]
fn a_note_says_nothing_that_it_does_not_have() {
    let note = json!({
        "operation": "send", "request": "r-8f2k1q9z", "to": "tom", "type": "note", "subject": "Done",
    });

    let read = serde_json::from_value(note.clone()).expect("read");
    let WalkieTalkieOperation::Send(read) = read else {
        panic!("it is a message to send")
    };

    let written = serde_json::to_value(OperationRequest::new(&read)).expect("written");
    assert_eq!(written, note);
}

#[test]
fn a_request_that_says_who_asks_is_refused() {
    let note = json!({
        "operation": "send", "request": "r-8f2k1q9z", "to": "tom", "type": "note", "subject": "Done",
    });
    let question = json!({
        "operation": "ask", "request": "r-8f2k1q9z", "to": "tom", "question": "Which base?",
    });
    let reply = json!({
        "operation": "reply", "request": "r-55e0aa21", "message": "msg-7f3a9c-813", "body": "On main.",
    });
    for mut request in [note, question, reply] {
        assert!(serde_json::from_value::<WalkieTalkieOperation>(request.clone()).is_ok());
        request["from"] = json!("tom");

        let refused = serde_json::from_value::<WalkieTalkieOperation>(request).unwrap_err();

        let refused = refused.to_string();
        assert!(refused.contains("unknown field `from`"), "{refused}");
    }
}

#[test]
fn an_answer_has_the_whole_address_and_who_reads_it() {
    let sent = |to: &str, reaches| Sent {
        id: "msg-7f3a9c-813".parse().unwrap(),
        safehouse: "sh-7f3a9c-813".parse().unwrap(),
        to: to.parse().unwrap(),
        reaches,
        closes: None,
    };
    let json = |to: &str, reaches: Value| json!({ "id": "msg-7f3a9c-813", "safehouse": "sh-7f3a9c-813", "to": to, "reaches": reaches });
    let session = Reaches::Session {
        session: "claude@kp/api".parse().unwrap(),
    };

    travels(
        &sent("claude@kp/api", session),
        json(
            "claude@kp/api",
            json!({ "state": "session", "session": "claude@kp/api" }),
        ),
    );
    travels(
        &sent("tom", Reaches::Me),
        json("tom", json!({ "state": "me" })),
    );
    travels(
        &sent("kp/api", Reaches::NobodyYet),
        json("kp/api", json!({ "state": "nobody-yet" })),
    );
    travels(
        &sent("kp/api", Reaches::WorkspaceEnded),
        json("kp/api", json!({ "state": "workspace-ended" })),
    );
    travels(
        &sent("kp/api", Reaches::NotKnown),
        json("kp/api", json!({ "state": "not-known" })),
    );
    travels(
        &sent(
            "claude@kp/api",
            Reaches::SessionWithoutAddress {
                session: "claude@kp/api".parse().unwrap(),
            },
        ),
        json(
            "claude@kp/api",
            json!({ "state": "session-without-address", "session": "claude@kp/api" }),
        ),
    );
    let later = json("kp/api", json!({ "state": "a-crowd", "of": 7 }));
    let read: Sent = serde_json::from_value(later).expect("it says that it was sent");
    assert_eq!(read, sent("kp/api", Reaches::Unknown));
    let ended = Reaches::SessionEnded {
        session: "claude@kp/api".parse().unwrap(),
    };
    let mut closing = json(
        "claude@kp/api",
        json!({ "state": "session-ended", "session": "claude@kp/api" }),
    );
    closing["closes"] = json!("msg-7f3a9c-809");
    travels(
        &Sent {
            closes: Some("msg-7f3a9c-809".parse().unwrap()),
            ..sent("claude@kp/api", ended)
        },
        closing,
    );
}

#[test]
fn a_check_is_the_messages_and_how_many_are_left() {
    let checked = Checked {
        address: "tom".parse().unwrap(),
        messages: vec![message()],
        closed: vec!["msg-7f3a9c-815".parse().unwrap()],
        unreadable: vec!["msg-7f3a9c-814".parse().unwrap()],
        more_unreadable: 2,
        left: 3,
        not_marked: Some(NotMarked {
            reason: "the disk is full".to_owned(),
        }),
        workspace_not_known: Some(WorkspaceNotKnown {
            reason: "it is torn".to_owned(),
        }),
        waits_for_main: Some(WaitsForMain {
            workspace: "kp/docs".parse().unwrap(),
            unread: 2,
        }),
    };
    let none = Checked {
        messages: vec![],
        closed: vec![],
        unreadable: vec![],
        more_unreadable: 0,
        left: 0,
        not_marked: None,
        workspace_not_known: None,
        waits_for_main: None,
        ..checked.clone()
    };

    travels(
        &checked,
        json!({
            "address": "tom", "messages": [message_json()], "closed": ["msg-7f3a9c-815"],
            "unreadable": ["msg-7f3a9c-814"], "more_unreadable": 2, "left": 3,
            "not_marked": { "reason": "the disk is full" },
            "workspace_not_known": { "reason": "it is torn" },
            "waits_for_main": { "workspace": "kp/docs", "unread": 2 },
        }),
    );
    travels(
        &none,
        json!({ "address": "tom", "messages": [], "left": 0 }),
    );
}

#[test]
fn an_answer_says_whose_question_it_answers_and_no_subject() {
    let answer = Message {
        kind: Kind::Answer,
        from: "tom".parse().unwrap(),
        written_by: Writer::User,
        to: "claude@kp/0.19/api".parse().unwrap(),
        asked_by: Some("claude@kp/0.19/api".parse().unwrap()),
        subject: None,
        body: text("Yes."),
        asks: None,
        cut: None,
        ..message()
    };

    travels(
        &answer,
        json!({
            "id": "msg-7f3a9c-815", "safehouse": "sh-7f3a9c-813", "type": "answer", "from": "tom",
            "written_by": "user", "to": "claude@kp/0.19/api", "in_reply_to": "msg-7f3a9c-813",
            "asked_by": "claude@kp/0.19/api", "body": "Yes.", "sent_at": "1970-01-01T00:00:00Z",
        }),
    );
}

#[test]
fn a_mark_says_one_thing_whole_or_is_refused() {
    let refused = [
        json!({ "safehouse": "sh-7f3a9c-813", "up_to": 815, "messages": ["msg-7f3a9c-819"] }),
        json!({ "safehouse": "sh-7f3a9c-813", "messages": ["msg-7f3a9c-819"] }),
        json!({ "up_to": 815, "messages": ["msg-7f3a9c-819"] }),
        json!({ "safehouse": "sh-7f3a9c-813" }),
        json!({ "up_to": 815 }),
        json!({}),
    ];
    for mut mark in refused {
        mark["operation"] = json!("mark");
        mark["as"] = json!("read");
        let read = serde_json::from_value::<WalkieTalkieOperation>(mark.clone());
        assert!(read.is_err(), "{mark}");
    }
}

#[test]
fn a_message_of_a_later_version_holds_up_no_other() {
    let mut later = message_json();
    later["type"] = json!("done");
    later["written_by"] = json!("komrade");
    let checked = json!({ "address": "tom", "messages": [later, message_json()], "left": 0 });

    let read: Checked = serde_json::from_value(checked).expect("read");

    let first = &read.messages[0];
    assert_eq!(
        (first.kind, first.written_by),
        (Kind::Unknown, Writer::Unknown)
    );
    assert_eq!(read.messages[1], message());
}

#[test]
fn a_list_and_a_safehouse_have_their_form() {
    let listed = ListedSafehouses {
        of: "tom".parse().unwrap(),
        safehouses: vec![safehouse(813, 2)],
        unreadable: vec![],
        more: true,
        workspace_not_known: None,
    };
    let torn = ListedSafehouses {
        unreadable: vec!["sh-7f3a9c-811".parse().unwrap()],
        ..listed.clone()
    };
    let read = ReadSafehouse {
        id: "sh-7f3a9c-813".parse().unwrap(),
        messages: vec![message()],
    };

    travels(
        &listed,
        json!({ "of": "tom", "safehouses": [safehouse_json()], "more": true }),
    );
    travels(
        &torn,
        json!({
            "of": "tom", "safehouses": [safehouse_json()], "unreadable": ["sh-7f3a9c-811"], "more": true,
        }),
    );
    travels(
        &read,
        json!({ "id": "sh-7f3a9c-813", "messages": [message_json()] }),
    );
}

#[test]
fn the_last_message_is_read_or_said_to_be_damaged() {
    let last = LastMessage::Read {
        kind: Kind::Answer,
        from: "tom".parse().unwrap(),
        written_by: Writer::User,
        text: text("Release it"),
    };
    let json = json!({
        "state": "read", "type": "answer", "from": "tom", "written_by": "user", "text": "Release it",
    });
    let mut listed = safehouse_json();
    listed["last"] = json.clone();

    travels(&last, json);
    travels(&LastMessage::Unreadable, json!({ "state": "unreadable" }));
    let later: LastMessage = serde_json::from_value(json!({ "state": "sealed" })).expect("read");
    assert_eq!(later, LastMessage::Unknown);
    assert!(!format!("{last:?}").contains("Release"));
    let safehouse = ListedSafehouse {
        last: Some(last),
        ..safehouse(813, 2)
    };
    travels(&safehouse, listed);
}

#[test]
fn every_refusal_is_named_and_holds_what_a_client_needs() {
    let reason = || "the disk is full".to_owned();
    let api = || "claude@kp/0.19/api".parse().unwrap();
    let old = || "kp/old".parse().unwrap();

    travels(&SendError::NoAddress, json!({ "error": "no-address" }));
    travels(
        &SendError::UnknownAddress {
            address: "claude@apy".to_owned(),
            nearest: vec![api()],
        },
        json!({ "error": "unknown-address", "address": "claude@apy", "nearest": ["claude@kp/0.19/api"] }),
    );
    travels(
        &SendError::AmbiguousAddress {
            address: "claude@api".to_owned(),
            matches: vec![api()],
        },
        json!({ "error": "ambiguous-address", "address": "claude@api", "matches": ["claude@kp/0.19/api"] }),
    );
    travels(
        &SendError::AddressesNotKnown { reason: reason() },
        json!({ "error": "addresses-not-known", "reason": "the disk is full" }),
    );
    travels(
        &SendError::WorkspaceGone {
            workspace: old(),
            how: Ended::Archived,
        },
        json!({ "error": "workspace-gone", "workspace": "kp/old", "how": "archived" }),
    );
    travels(&SendError::NotASession, json!({ "error": "not-a-session" }));
    let lacks = vec![
        Lacking::WhatAnswersLeadTo {
            answers: vec![1, 2],
        },
        Lacking::Advice,
    ];
    travels(
        &SendError::GoesBack { lacks },
        json!({
            "error": "goes-back",
            "lacks": [{ "lacking": "what-answers-lead-to", "answers": [1, 2] }, { "lacking": "advice" }],
        }),
    );
    travels(
        &SendError::NoSuchMessage {
            message: "813".parse().unwrap(),
        },
        json!({ "error": "no-such-message", "message": "813" }),
    );
    travels(&SendError::ToYourself, json!({ "error": "to-yourself" }));
    travels(
        &SendError::NoSuchSafehouse {
            safehouse: "sh-7f3a9c-813".parse().unwrap(),
        },
        json!({ "error": "no-such-safehouse", "safehouse": "sh-7f3a9c-813" }),
    );
    travels(
        &SendError::NotValid {
            field: Field::Subject,
            reason: "it is empty".to_owned(),
        },
        json!({ "error": "not-valid", "field": "subject", "reason": "it is empty" }),
    );
    travels(
        &SendError::RequestUsed {
            request: "r-8f2k1q9z".to_owned(),
        },
        json!({ "error": "request-used", "request": "r-8f2k1q9z" }),
    );
    travels(
        &SendError::SafehouseFull { most: 200 },
        json!({ "error": "safehouse-full", "most": 200 }),
    );
    travels(
        &SendError::MailboxFull { most: 500 },
        json!({ "error": "mailbox-full", "most": 500 }),
    );
    travels(
        &SendError::TooMany {
            most: 60,
            again_at: Timestamp::UNIX_EPOCH,
        },
        json!({ "error": "too-many", "most": 60, "again_at": "1970-01-01T00:00:00Z" }),
    );
    travels(
        &SendError::NotKept {
            request: "r-8f2k1q9z".to_owned(),
            reason: reason(),
        },
        json!({ "error": "not-kept", "request": "r-8f2k1q9z", "reason": "the disk is full" }),
    );
    travels(
        &SendError::EarlierNotRead {
            request: "r-8f2k1q9z".to_owned(),
            reason: reason(),
        },
        json!({ "error": "earlier-not-read", "request": "r-8f2k1q9z", "reason": "the disk is full" }),
    );
    travels(
        &SendError::EarlierDamaged {
            request: "r-8f2k1q9z".to_owned(),
            reason: reason(),
        },
        json!({ "error": "earlier-damaged", "request": "r-8f2k1q9z", "reason": "the disk is full" }),
    );
    travels(
        &SendError::NotRead { reason: reason() },
        json!({ "error": "not-read", "reason": "the disk is full" }),
    );
    travels(&Waited { arrived: true }, json!({ "arrived": true }));
    travels(
        &CheckError::NoSuchQuestion {
            question: "msg-7f3a9c-820".parse().unwrap(),
        },
        json!({ "error": "no-such-question", "question": "msg-7f3a9c-820" }),
    );
    travels(
        &CheckError::NotRead { reason: reason() },
        json!({ "error": "not-read", "reason": "the disk is full" }),
    );
    travels(
        &CheckError::NotReadNow { reason: reason() },
        json!({ "error": "not-read-now", "reason": "the disk is full" }),
    );
    travels(
        &ListError::NotYours { address: api() },
        json!({ "error": "not-yours", "address": "claude@kp/0.19/api" }),
    );
    travels(
        &ReadError::NotFound {
            of: "813".to_owned(),
        },
        json!({ "error": "not-found", "of": "813" }),
    );
    travels(
        &ListError::ScopeNotYours,
        json!({ "error": "scope-not-yours" }),
    );
    travels(&MarkError::NotYours, json!({ "error": "not-yours" }));
    travels(
        &MarkError::NotMarked { reason: reason() },
        json!({ "error": "not-marked", "reason": "the disk is full" }),
    );
}

/// A question to me, of whose body the beginning is there.
fn waiting(number: u64) -> Waiting {
    Waiting {
        message: format!("msg-7f3a9c-{number}").parse().unwrap(),
        safehouse: "sh-7f3a9c-813".parse().unwrap(),
        kind: Kind::Question,
        from: "claude@kp/0.19/api".parse().unwrap(),
        session: Some("a1b2c3d4".into()),
        subject: Some(text("Which base?")),
        body: text("It is the fix"),
        asks: Some(Box::new(Asks {
            undoing: Some(Undoing::Final),
            ..Asks::default()
        })),
        instead_of: None,
        sent_at: Timestamp::UNIX_EPOCH,
        cut: Some(Cut { of: 4_001 }),
    }
}

#[test]
fn my_mail_is_brought_to_a_later_one_by_its_changes() {
    let before = MyMail {
        me: "tom".parse().unwrap(),
        unread: 1,
        waits: vec![waiting(809), waiting(815)],
        went_on: vec![],
        safehouses: vec![safehouse(811, 1), safehouse(813, 2)],
        unreadable: vec![],
    };
    let later = MyMail {
        unread: 0,
        waits: vec![waiting(809), waiting(812), waiting(816)],
        safehouses: vec![safehouse(812, 1), safehouse(813, 3)],
        unreadable: vec!["sh-7f3a9c-810".parse().unwrap()],
        ..before.clone()
    };

    let changes = before.changes_to(&later);
    let mut brought = before.clone();
    for change in changes.clone() {
        brought.apply(change);
    }

    assert_eq!(brought, later);
    assert_eq!(changes.len(), 8);
    assert_eq!(later.changes_to(&later), []);
    travels(
        &MyMail {
            waits: vec![waiting(815)],
            safehouses: vec![safehouse(813, 2)],
            ..before
        },
        json!({
            "me": "tom", "unread": 1,
            "waits": [{
                "message": "msg-7f3a9c-815", "safehouse": "sh-7f3a9c-813", "type": "question",
                "from": "claude@kp/0.19/api", "session": "a1b2c3d4", "subject": "Which base?",
                "body": "It is the fix", "asks": { "undoing": "final" },
                "sent_at": "1970-01-01T00:00:00Z", "cut": { "of": 4_001 },
            }],
            "safehouses": [safehouse_json()],
        }),
    );
    travels(
        &changes[0],
        json!({ "change": "unread-changed", "unread": 0 }),
    );
    let MyMailChange::WaitingChanged { waiting: came } = &changes[1] else {
        panic!("one that came is told by itself: {changes:?}")
    };
    travels(
        &changes[1],
        json!({ "change": "waiting-changed", "waiting": came }),
    );
    travels(
        &changes[3],
        json!({ "change": "waiting-left", "message": "msg-7f3a9c-815" }),
    );
    travels(
        &MyMailChange::SafehouseChanged {
            safehouse: Box::new(safehouse(813, 2)),
        },
        json!({ "change": "safehouse-changed", "safehouse": safehouse_json() }),
    );
    travels(
        &changes[6],
        json!({ "change": "safehouse-left", "id": "sh-7f3a9c-811" }),
    );
    travels(
        &changes[7],
        json!({ "change": "unreadable-changed", "unreadable": ["sh-7f3a9c-810"] }),
    );
}

#[test]
fn a_question_that_went_on_without_me_is_told_whole_and_leaves_by_what_said_so() {
    let went_on = |number: u64| WentOnWithoutMe {
        message: format!("msg-7f3a9c-{number}").parse().unwrap(),
        with: text("release"),
        took: Some(1),
        sent_at: Timestamp::UNIX_EPOCH,
        question: Waiting {
            instead_of: Some("msg-7f3a9c-809".parse().unwrap()),
            asks: None,
            cut: None,
            ..waiting(815)
        },
    };
    let before = MyMail {
        me: "tom".parse().unwrap(),
        unread: 1,
        waits: vec![],
        went_on: vec![went_on(818), went_on(820)],
        safehouses: vec![],
        unreadable: vec![],
    };
    let later = MyMail {
        went_on: vec![went_on(819), went_on(820)],
        ..before.clone()
    };

    let changes = before.changes_to(&later);
    let mut brought = before;
    for change in changes.clone() {
        brought.apply(change);
    }

    assert_eq!(brought, later);
    let [came, left] = &changes[..] else {
        panic!("one came and one left: {changes:?}")
    };
    travels(
        came,
        json!({ "change": "went-on-changed", "went_on": {
            "message": "msg-7f3a9c-819", "with": "release", "took": 1, "sent_at": "1970-01-01T00:00:00Z",
            "question": {
                "message": "msg-7f3a9c-815", "safehouse": "sh-7f3a9c-813", "type": "question",
                "from": "claude@kp/0.19/api", "session": "a1b2c3d4", "subject": "Which base?",
                "body": "It is the fix", "instead_of": "msg-7f3a9c-809",
                "sent_at": "1970-01-01T00:00:00Z",
            },
        } }),
    );
    travels(
        left,
        json!({ "change": "went-on-left", "message": "msg-7f3a9c-818" }),
    );
}

#[test]
fn what_closes_a_question_is_asked_for_and_refused_in_its_own_words() {
    let taken = json!({ "operation": "take-back", "request": "r-7d02fe3a", "question": "815" });
    let mut unknown = taken.clone();
    unknown["from"] = json!("tom");
    assert!(serde_json::from_value::<WalkieTalkieOperation>(taken).is_ok());
    assert!(serde_json::from_value::<WalkieTalkieOperation>(unknown).is_err());
    let better = json!({
        "operation": "ask", "request": "r-3b90ce17", "instead_of": "815", "question": "Which base?",
    });
    let Ok(WalkieTalkieOperation::Ask(better)) = serde_json::from_value(better) else {
        panic!("nobody has to be named")
    };
    assert_eq!((better.to, better.instead_of), (None, "815".parse().ok()));
    travels(&Kind::TakenBack, json!("taken-back"));
    travels(&Kind::WentOn, json!("went-on"));

    let (question, by) = ("msg-7f3a9c-815", "msg-7f3a9c-816");
    let id = |id: &str| id.parse::<MessageId>().unwrap();
    travels(
        &SendError::NotYourQuestion {
            message: id(question),
        },
        json!({ "error": "not-your-question", "message": question }),
    );
    travels(
        &SendError::Answered {
            question: id(question),
            answer: id(by),
        },
        json!({ "error": "answered", "question": question, "answer": by }),
    );
    travels(
        &SendError::Closed {
            question: id(question),
            by: id(by),
        },
        json!({ "error": "closed", "question": question, "by": by }),
    );
    travels(
        &SendError::IsFinal {
            question: id(question),
        },
        json!({ "error": "is-final", "question": question }),
    );
    travels(
        &SendError::StaysFinal {
            question: id(question),
        },
        json!({ "error": "stays-final", "question": question }),
    );
    travels(
        &SendError::NoSuchAnswer {
            question: id(question),
            answer: 3,
            given: 2,
        },
        json!({ "error": "no-such-answer", "question": question, "answer": 3, "given": 2 }),
    );
    travels(
        &SendError::AskedOfAnother {
            asked: "tom".parse().unwrap(),
        },
        json!({ "error": "asked-of-another", "asked": "tom" }),
    );
    travels(
        &CheckError::NoAnswerComes {
            question: id(question),
            by: id(by),
        },
        json!({ "error": "no-answer-comes", "question": question, "by": by }),
    );
}

#[test]
fn a_change_of_a_later_version_is_read_and_changes_nothing() {
    let later = json!({ "change": "muted", "until": "1970-01-01T00:00:00Z" });
    let mut mine = MyMail {
        me: "tom".parse().unwrap(),
        unread: 1,
        waits: vec![],
        went_on: vec![],
        safehouses: vec![safehouse(813, 2)],
        unreadable: vec![],
    };
    let before = mine.clone();

    let change: MyMailChange = serde_json::from_value(later).expect("read");
    mine.apply(change.clone());

    assert_eq!(change, MyMailChange::Unknown);
    assert_eq!(mine, before);
}

#[test]
fn no_debug_says_what_was_written() {
    let said = format!("{:?} {:?} {:?}", question(), message(), safehouse(813, 2));

    for written in ["Which base", "Release", "release/0.19"] {
        assert!(!said.contains(written), "{said}");
    }
}

#[test]
fn a_question_that_goes_back_says_what_is_missing() {
    let one = Lacking::WhatAnswersLeadTo { answers: vec![2] };
    let several = Lacking::WhatAnswersLeadTo {
        answers: vec![1, 3],
    };
    let said = |lacks| SendError::GoesBack { lacks }.to_string();

    assert_eq!(
        said(vec![one, Lacking::Advice]),
        "the question does not say what answer 2 leads to, and what the asker would do"
    );
    assert_eq!(
        said(vec![several]),
        "the question does not say what the answers 1 and 3 lead to"
    );
}

#[test]
fn a_part_of_a_question_that_a_daemon_does_not_know_is_refused_and_one_that_a_client_does_not_know_is_there()
 {
    let ask = json!({ "request": "r-1c77x0ab", "to": "tom", "question": "Which base?" });
    assert!(serde_json::from_value::<Ask>(ask.clone()).is_ok());
    let send = json!({
        "request": "r-1c77x0ab", "to": "tom", "type": "question", "subject": "Which base?",
    });
    let final_answer = json!([{ "answer": "main", "leads_to": "it ships", "final": true }]);
    let recommends = json!({ "advises": "recommends", "answer": 1, "why": "it ships", "sure": 1 });
    let no_preference = json!({ "advises": "no-preference", "why": "it rains", "sure": 1 });
    for (part, unknown, says) in [
        ("goes_on_at", json!("15:00"), "`goes_on_at`"),
        ("options", final_answer.clone(), "`final`"),
        ("advice", recommends.clone(), "`sure`"),
        ("advice", no_preference, "`sure`"),
    ] {
        let mut later = ask.clone();
        later[part] = unknown;
        let refused = serde_json::from_value::<Ask>(later).unwrap_err();
        assert!(refused.to_string().contains(says), "{part}: {refused}");
    }
    let mut later = send;
    assert!(serde_json::from_value::<Send>(later.clone()).is_ok());
    later["options"] = final_answer.clone();
    assert!(serde_json::from_value::<Send>(later).is_err());

    let read: Asks =
        serde_json::from_value(json!({ "options": final_answer, "advice": recommends })).unwrap();
    assert_eq!(read.options[0].leads_to, Some(text("it ships")));
    assert!(matches!(
        read.advice,
        Some(Advice::Recommends { answer: 1, .. })
    ));
    let asks: Asks = serde_json::from_value(json!({
        "advice": { "advises": "to-wait", "why": "it rains" }, "undoing": "in-an-hour",
    }))
    .unwrap();
    assert_eq!(asks.advice, Some(Advice::Unknown));
    assert_eq!(asks.undoing, Some(Undoing::Unknown));
}
