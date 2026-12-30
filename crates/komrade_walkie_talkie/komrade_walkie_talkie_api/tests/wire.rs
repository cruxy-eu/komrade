//! The JSON of the Walkie Talkie, as another version of komrade reads and writes it.

use std::collections::BTreeSet;
use std::fmt::Debug;

use komrade_control_api::{AnyOperation, Operation, OperationRequest};
use komrade_walkie_talkie_api::{
    AgentProcess, Check, CheckError, Checked, Cut, Delivery, DeliveryError, DeliveryPrinted, Ended,
    Field, HandedMail, KeptMessage, Kind, LastMessage, ListError, ListMessages, ListSafehouses,
    ListedMessages, ListedSafehouse, ListedSafehouses, MailText, Mark, MarkAs, MarkError, Message,
    MessagesError, MessagesOf, Moment, MyMail, MyMailChange, Newest, NewestChange, NotMarked, Only,
    Opener, Reaches, Read, ReadError, ReadSafehouse, RepliedTo, Reply, Rest, Scope, Send,
    SendError, SendKind, Sent, Since, TakeDelivery, Takes, Then, Timestamp, ToMark, Turn, Unread,
    UnreadMessage, WaitForMail, WaitToWake, Waited, WaitsForMain, Wake, WalkieTalkieOperation,
    WorkspaceNotKnown, Writer,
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

fn escalation() -> Send {
    Send {
        request: "r-8f2k1q9z".to_owned(),
        to: "claude@api".to_owned(),
        kind: SendKind::Escalation,
        subject: text("Which base?"),
        body: text("Release or main?"),
        near: Some("kp/0.19/main".parse().unwrap()),
        r#in: Some("sh-7f3a9c-813".parse().unwrap()),
    }
}

fn message() -> Message {
    Message {
        id: "msg-7f3a9c-815".parse().unwrap(),
        safehouse: "sh-7f3a9c-813".parse().unwrap(),
        kind: Kind::Note,
        from: "claude@kp/0.19/api".parse().unwrap(),
        written_by: Writer::Agent,
        to: "tom".parse().unwrap(),
        in_reply_to: Some(RepliedTo {
            message: "msg-7f3a9c-813".parse().unwrap(),
            from: "claude@kp/0.19/main".parse().unwrap(),
        }),
        subject: Some(text("Which base?")),
        body: text("Release"),
        sent_at: Timestamp::UNIX_EPOCH,
        cut: Some(Cut { of: 41_200 }),
    }
}

fn message_json() -> Value {
    json!({
        "id": "msg-7f3a9c-815", "safehouse": "sh-7f3a9c-813", "type": "note",
        "from": "claude@kp/0.19/api", "written_by": "agent", "to": "tom",
        "in_reply_to": { "message": "msg-7f3a9c-813", "from": "claude@kp/0.19/main" },
        "subject": "Which base?", "body": "Release",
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
        last_at: Timestamp::UNIX_EPOCH,
        last: None,
    }
}

fn safehouse_json() -> Value {
    json!({
        "id": "sh-7f3a9c-813", "subject": "Which base?",
        "opened_by": { "from": "claude@kp/0.19/api", "written_by": "agent" }, "with": ["claude@kp/0.19/api", "tom"],
        "messages": 2, "unread": 1, "last_at": "1970-01-01T00:00:00Z",
    })
}

fn name(operation: &WalkieTalkieOperation) -> &'static str {
    match operation {
        WalkieTalkieOperation::Send(_) => Send::NAME,
        WalkieTalkieOperation::Reply(_) => Reply::NAME,
        WalkieTalkieOperation::Check(_) => Check::NAME,
        WalkieTalkieOperation::WaitForMail(_) => WaitForMail::NAME,
        WalkieTalkieOperation::TakeDelivery(_) => TakeDelivery::NAME,
        WalkieTalkieOperation::DeliveryPrinted(_) => DeliveryPrinted::NAME,
        WalkieTalkieOperation::WaitToWake(_) => WaitToWake::NAME,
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
fn whoever_waits_to_wake_an_agent_is_told_whose_mail_it_is_or_to_go() {
    let now = Wake::Now {
        address: "claude@kp/0.19/main".parse().unwrap(),
    };
    travels(
        &now,
        json!({ "is": "now", "address": "claude@kp/0.19/main" }),
    );
    travels(&Wake::NotYet, json!({ "is": "not-yet" }));
    travels(&Wake::LetGo, json!({ "is": "let-go" }));
}

#[test]
fn a_delivery_leaves_out_what_there_is_not() {
    let nothing = HandedMail {
        address: "claude@kp/0.19/main".parse().unwrap(),
        messages: vec![],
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
            given_before: vec!["msg-7f3a9c-811".parse().unwrap()],
            unreadable: vec!["msg-7f3a9c-812".parse().unwrap()],
            rest: Some(Rest::WaitsForACheck { messages: 3 }),
            workspace_not_known: Some(WorkspaceNotKnown {
                reason: "it is torn".to_owned(),
            }),
            ..nothing
        }),
        json!({
            "is": "mail", "address": "claude@kp/0.19/main", "messages": [message_json()],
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
        only: BTreeSet::from([Only::Unread]),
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
            request(&escalation()),
            json!({
                "operation": "send", "request": "r-8f2k1q9z", "to": "claude@api", "type": "escalation",
                "subject": "Which base?", "body": "Release or main?",
                "near": "kp/0.19/main", "in": "sh-7f3a9c-813",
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
                replies_to: None,
                then: Then::MarkRead,
                characters: 24_000,
            }),
            json!({ "operation": "check", "request": "r-0d4f7b12", "then": "mark-read", "characters": 24_000 }),
        ),
        (
            request(&Check {
                request: "r-0d4f7b12".to_owned(),
                replies_to: Some("msg-7f3a9c-820".parse().unwrap()),
                then: Then::LeaveUnread,
                characters: 24_000,
            }),
            json!({
                "operation": "check", "request": "r-0d4f7b12", "replies_to": "msg-7f3a9c-820",
                "then": "leave-unread", "characters": 24_000,
            }),
        ),
        (
            request(&WaitForMail { replies_to: None }),
            json!({ "operation": "wait-for-mail" }),
        ),
        (
            request(&WaitForMail {
                replies_to: Some("msg-7f3a9c-820".parse().unwrap()),
            }),
            json!({ "operation": "wait-for-mail", "replies_to": "msg-7f3a9c-820" }),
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
            request(&WaitToWake {
                agent: agent(),
                conversation: "7c41e0b2".to_owned(),
                since: 81_230_044,
            }),
            json!({
                "operation": "wait-to-wake", "agent": { "run": "run-1", "process": 4711 },
                "conversation": "7c41e0b2", "since": 81_230_044,
            }),
        ),
        (
            request(&list),
            json!({
                "operation": "safehouses", "of": { "typed": "claude@api" }, "only": ["unread"],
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
fn a_reply_names_what_it_replies_to_and_has_no_subject() {
    let reply = Message {
        subject: None,
        cut: None,
        ..message()
    };
    let mut json = message_json();
    let parts = json.as_object_mut().unwrap();
    parts.remove("subject");
    parts.remove("cut");

    travels(&reply, json);
}

#[test]
fn a_request_that_says_who_asks_is_refused() {
    let note = json!({
        "operation": "send", "request": "r-8f2k1q9z", "to": "tom", "type": "note", "subject": "Done",
    });
    let reply = json!({
        "operation": "reply", "request": "r-55e0aa21", "message": "msg-7f3a9c-813", "body": "On main.",
    });
    for mut request in [note, reply] {
        assert!(serde_json::from_value::<WalkieTalkieOperation>(request.clone()).is_ok());
        request["from"] = json!("tom");

        let refused = serde_json::from_value::<WalkieTalkieOperation>(request).unwrap_err();

        let refused = refused.to_string();
        assert!(refused.contains("unknown field `from`"), "{refused}");
    }
}

#[test]
fn what_was_sent_has_the_whole_address_and_who_reads_it() {
    let sent = |to: &str, reaches| Sent {
        id: "msg-7f3a9c-813".parse().unwrap(),
        safehouse: "sh-7f3a9c-813".parse().unwrap(),
        to: to.parse().unwrap(),
        reaches,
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
    travels(
        &sent(
            "claude@kp/api",
            Reaches::NoAgent {
                session: "claude@kp/api".parse().unwrap(),
            },
        ),
        json(
            "claude@kp/api",
            json!({ "state": "no-agent", "session": "claude@kp/api" }),
        ),
    );
    let later = json("kp/api", json!({ "state": "a-crowd", "of": 7 }));
    let read: Sent = serde_json::from_value(later).expect("it says that it was sent");
    assert_eq!(read, sent("kp/api", Reaches::Unknown));
    let ended = Reaches::SessionEnded {
        session: "claude@kp/api".parse().unwrap(),
    };
    travels(
        &sent("claude@kp/api", ended),
        json(
            "claude@kp/api",
            json!({ "state": "session-ended", "session": "claude@kp/api" }),
        ),
    );
}

#[test]
fn a_check_is_the_messages_and_how_many_are_left() {
    let checked = Checked {
        address: "tom".parse().unwrap(),
        messages: vec![message()],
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
            "address": "tom", "messages": [message_json()],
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
        kind: Kind::Note,
        from: "tom".parse().unwrap(),
        written_by: Writer::User,
        text: text("Release it"),
    };
    let json = json!({
        "state": "read", "type": "note", "from": "tom", "written_by": "user", "text": "Release it",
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
    travels(
        &SendError::NoSuchMessage {
            message: "813".parse().unwrap(),
        },
        json!({ "error": "no-such-message", "message": "813" }),
    );
    travels(&SendError::ToYourself, json!({ "error": "to-yourself" }));
    travels(
        &SendError::EscalationToUser,
        json!({ "error": "escalation-to-user" }),
    );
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
        &CheckError::NotSentByYou {
            message: "msg-7f3a9c-820".parse().unwrap(),
        },
        json!({ "error": "not-sent-by-you", "message": "msg-7f3a9c-820" }),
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

#[test]
fn my_mail_is_brought_to_a_later_one_by_its_changes() {
    let before = MyMail {
        me: "tom".parse().unwrap(),
        unread: 1,
        safehouses: vec![safehouse(811, 1), safehouse(813, 2)],
        unreadable: vec![],
    };
    let later = MyMail {
        unread: 0,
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
    assert_eq!(changes.len(), 5);
    assert_eq!(later.changes_to(&later), []);
    travels(
        &MyMail {
            safehouses: vec![safehouse(813, 2)],
            ..before
        },
        json!({
            "me": "tom", "unread": 1,
            "safehouses": [safehouse_json()],
        }),
    );
    travels(
        &changes[0],
        json!({ "change": "unread-changed", "unread": 0 }),
    );
    travels(
        &MyMailChange::SafehouseChanged {
            safehouse: Box::new(safehouse(813, 2)),
        },
        json!({ "change": "safehouse-changed", "safehouse": safehouse_json() }),
    );
    travels(
        &changes[3],
        json!({ "change": "safehouse-left", "id": "sh-7f3a9c-811" }),
    );
    travels(
        &changes[4],
        json!({ "change": "unreadable-changed", "unreadable": ["sh-7f3a9c-810"] }),
    );
}

#[test]
fn a_change_of_a_later_version_is_read_and_changes_nothing() {
    let later = json!({ "change": "muted", "until": "1970-01-01T00:00:00Z" });
    let mut mine = MyMail {
        me: "tom".parse().unwrap(),
        unread: 1,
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
    let said = format!("{:?} {:?} {:?}", escalation(), message(), safehouse(813, 2));

    for written in ["Which base", "Release"] {
        assert!(!said.contains(written), "{said}");
    }
}
