//! The JSON of everything that the control plane carries for any feature:
//! the request envelope, `RequestError` and every message of a live stream,
//! and the query that names a subject.
//!
//! A small feature of the tests' own stands in for a real one.

use std::collections::BTreeSet;

use komrade_control_api::{
    AnyOperation, AttachMessage, Change, Feature, FollowerMessage, Operation, OperationRequest,
    RequestError, RequestedOperation, Revision, RunId, SUBJECT_NOT_KNOWN, Snapshot, StreamMessage,
    Subject,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

struct Notes;

impl Feature for Notes {
    const NAME: &'static str = "notes";
    type Operation = NoteOperation;
    type State = NoteState;
    type Change = NoteChange;
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
enum NoteOperation {
    AddNote(AddNote),
    ListNotes(ListNotes),
}

impl AnyOperation for NoteOperation {
    const NAMES: &'static [&'static str] = &[AddNote::NAME, ListNotes::NAME];
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct AddNote {
    name: String,
    text: String,
}

impl Operation for AddNote {
    type Feature = Notes;
    const NAME: &'static str = "add-note";
    type Answer = Revision;
    type Error = AddNoteError;
}

#[derive(Debug, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
enum AddNoteError {
    #[error("a note named `{name}` is there already")]
    Taken { name: String },
}

/// An operation without keys.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct ListNotes {}

impl Operation for ListNotes {
    type Feature = Notes;
    const NAME: &'static str = "list-notes";
    type Answer = Vec<String>;
    type Error = ListNotesError;
}

/// The error of an operation that cannot fail.
#[derive(Debug, PartialEq, thiserror::Error, Serialize, Deserialize)]
enum ListNotesError {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct NoteState {
    notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
enum NoteChange {
    NoteAdded { name: String },
}

type NoteMessage = StreamMessage<NoteState, NoteChange>;

/// One note, as a subject of the feature.
struct Note;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct NoteName {
    folder: String,
    name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct NoteText {
    text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
enum NoteTextChange {
    TextChanged { text: String },
}

impl Subject for Note {
    type Feature = Notes;
    const KIND: &'static str = "note";
    type Name = NoteName;
    type State = NoteText;
    type Change = NoteTextChange;
}

const RUN: RunId = RunId::from_random_bits(0x9f86_d081_884c_7d65);

fn first_note() -> AddNote {
    AddNote {
        name: "first".to_owned(),
        text: "some text".to_owned(),
    }
}

mod operations {
    use super::*;

    #[test]
    fn a_request_is_the_operation_by_its_name_with_its_keys_next_to_it() {
        let add = first_note();

        let request =
            serde_json::to_value(OperationRequest::new(&add)).expect("a request has a form");

        assert_eq!(
            request,
            json!({ "operation": "add-note", "name": "first", "text": "some text" })
        );
    }

    #[test]
    fn a_request_of_an_operation_without_keys_is_its_name_alone() {
        let request = serde_json::to_value(OperationRequest::new(&ListNotes {}))
            .expect("a request has a form");

        assert_eq!(request, json!({ "operation": "list-notes" }));
    }

    #[test]
    fn a_feature_reads_the_request_as_its_operation() {
        let body = serde_json::to_string(&OperationRequest::new(&first_note()))
            .expect("a request has a form");

        let operation: NoteOperation =
            serde_json::from_str(&body).expect("an operation of the feature");

        assert_eq!(operation, NoteOperation::AddNote(first_note()));
    }

    /// The name of the operation that a variant holds. A new variant does not compile until it is named here.
    fn name(operation: &NoteOperation) -> &'static str {
        match operation {
            NoteOperation::AddNote(_) => AddNote::NAME,
            NoteOperation::ListNotes(_) => ListNotes::NAME,
        }
    }

    /// The name of `operation`, and the body of its request.
    fn request<O: Operation>(operation: O) -> (&'static str, String) {
        let body = serde_json::to_string(&OperationRequest::new(&operation))
            .expect("a request has a form");
        (O::NAME, body)
    }

    #[test]
    fn the_names_of_the_feature_are_those_of_its_variants() {
        let every_operation = [request(first_note()), request(ListNotes {})];

        for (sent, body) in &every_operation {
            let read: NoteOperation =
                serde_json::from_str(body).expect("an operation of the feature");
            assert_eq!(name(&read), *sent);
        }
        let sent: BTreeSet<&str> = every_operation.iter().map(|(name, _)| *name).collect();
        assert_eq!(sent, NoteOperation::NAMES.iter().copied().collect());
        assert_eq!(sent.len(), NoteOperation::NAMES.len());
    }

    #[test]
    fn the_name_of_the_operation_is_read_without_its_keys() {
        let requested: RequestedOperation =
            serde_json::from_value(json!({ "operation": "add-note", "name": "first" }))
                .expect("an operation name");

        assert_eq!(requested.operation, AddNote::NAME);
        assert!(NoteOperation::NAMES.contains(&requested.operation.as_str()));
    }

    #[test]
    fn an_answer_is_the_form_of_its_type() {
        let answer: <AddNote as Operation>::Answer = Revision::new(42);

        assert_eq!(
            serde_json::to_value(answer).expect("an answer has a form"),
            json!(42)
        );
    }

    #[test]
    fn an_error_names_its_variant() {
        let error = AddNoteError::Taken {
            name: "first".to_owned(),
        };

        assert_eq!(
            serde_json::to_value(&error).expect("an error has a form"),
            json!({ "error": "taken", "name": "first" })
        );
    }
}

mod who_asks {
    use komrade_control_api::{Actor, Token};

    use super::*;

    #[test]
    fn an_actor_names_its_kind() {
        let session = |address: Option<&str>| Actor::Session {
            id: "a1b2c3d4".into(),
            address: address.map(|address| address.parse().expect("an address")),
        };
        for (actor, form) in [
            (Actor::Me, json!({ "actor": "me" })),
            (
                session(Some("claude@komrade/fix-inbox")),
                json!({ "actor": "session", "id": "a1b2c3d4", "address": "claude@komrade/fix-inbox" }),
            ),
            (
                session(None),
                json!({ "actor": "session", "id": "a1b2c3d4" }),
            ),
        ] {
            assert_eq!(serde_json::to_value(&actor).expect("a form"), form);
            assert_eq!(serde_json::from_value::<Actor>(form).expect("read"), actor);
        }
        for of_none in ["tom", "komrade/fix-inbox"] {
            let form = json!({ "actor": "session", "id": "a1b2c3d4", "address": of_none });
            assert!(serde_json::from_value::<Actor>(form).is_err(), "{of_none}");
        }
    }

    #[test]
    fn a_token_travels_and_is_shown_to_nobody() {
        let token = Token::new("a1b2c3d4.5f0c").expect("a token");

        assert_eq!(
            serde_json::to_value(&token).expect("a form"),
            json!("a1b2c3d4.5f0c")
        );
        assert_eq!(format!("{token:?}"), "Token(..)");
        for none in ["", "two words", "a\nb", "é"] {
            assert!(Token::new(none).is_err(), "{none:?}");
        }
    }
}

mod request_errors {
    use super::*;

    #[test]
    fn a_proof_that_does_not_hold_is_told_with_why() {
        let error = RequestError::NotProven {
            reason: "this session ended".to_owned(),
        };

        let form = json!({ "error": "not-proven", "reason": "this session ended" });
        assert_eq!(serde_json::to_value(&error).expect("a form"), form);
        assert_eq!(
            serde_json::from_value::<RequestError>(form).expect("a request error"),
            error
        );
    }

    #[test]
    fn a_live_state_that_is_not_for_who_asks_is_not_allowed() {
        let error = RequestError::NotAllowed {
            feature: Notes::NAME.to_owned(),
        };

        let form = json!({ "error": "not-allowed", "feature": "notes" });
        assert_eq!(serde_json::to_value(&error).expect("a form"), form);
        assert_eq!(
            serde_json::from_value::<RequestError>(form).expect("a request error"),
            error
        );
    }

    #[test]
    fn a_proof_that_could_not_be_checked_is_not_one_that_does_not_hold() {
        let error = RequestError::NotChecked {
            reason: "the sessions cannot be read".to_owned(),
        };

        let form = json!({ "error": "not-checked", "reason": "the sessions cannot be read" });
        assert_eq!(
            serde_json::to_value(&error).expect("a request error has a form"),
            form
        );
        assert_eq!(
            serde_json::from_value::<RequestError>(form).expect("a request error"),
            error
        );
    }

    #[test]
    fn a_feature_that_is_not_running_is_unavailable() {
        let error = RequestError::Unavailable {
            feature: Notes::NAME.to_owned(),
        };

        let form = json!({ "error": "unavailable", "feature": "notes" });
        assert_eq!(
            serde_json::to_value(&error).expect("a request error has a form"),
            form
        );
        assert_eq!(
            serde_json::from_value::<RequestError>(form).expect("a request error"),
            error
        );
        assert_eq!(error.to_string(), "the feature `notes` is not running");
    }

    #[test]
    fn a_feature_that_is_not_mounted_is_not_served() {
        let error = RequestError::NotServed {
            feature: Notes::NAME.to_owned(),
            operation: None,
            subject: None,
        };

        let form = json!({ "error": "not-served", "feature": "notes" });
        assert_eq!(
            serde_json::to_value(&error).expect("a request error has a form"),
            form
        );
        assert_eq!(
            serde_json::from_value::<RequestError>(form).expect("a request error"),
            error
        );
        assert_eq!(
            error.to_string(),
            "the daemon does not serve the feature `notes`"
        );
    }

    #[test]
    fn an_operation_that_the_feature_does_not_serve_is_named() {
        let error = RequestError::NotServed {
            feature: Notes::NAME.to_owned(),
            operation: Some("remove-note".to_owned()),
            subject: None,
        };

        let form = json!({ "error": "not-served", "feature": "notes", "operation": "remove-note" });
        assert_eq!(
            serde_json::to_value(&error).expect("a request error has a form"),
            form
        );
        assert_eq!(
            serde_json::from_value::<RequestError>(form).expect("a request error"),
            error
        );
        assert_eq!(
            error.to_string(),
            "the feature `notes` does not serve the operation `remove-note`"
        );
    }

    #[test]
    fn a_kind_of_subject_that_the_feature_serves_no_stream_of_is_named() {
        let error = RequestError::NotServed {
            feature: Notes::NAME.to_owned(),
            operation: None,
            subject: Some("folder".to_owned()),
        };

        let form = json!({ "error": "not-served", "feature": "notes", "subject": "folder" });
        assert_eq!(
            serde_json::to_value(&error).expect("a request error has a form"),
            form
        );
        assert_eq!(
            serde_json::from_value::<RequestError>(form).expect("a request error"),
            error
        );
        assert_eq!(
            error.to_string(),
            "the feature `notes` serves no stream of a subject of the kind `folder`"
        );
    }

    #[test]
    fn an_unreadable_request_says_why() {
        let error = RequestError::Unreadable {
            reason: "missing field `text`".to_owned(),
        };

        let form = json!({ "error": "unreadable", "reason": "missing field `text`" });
        assert_eq!(
            serde_json::to_value(&error).expect("a request error has a form"),
            form
        );
        assert_eq!(
            serde_json::from_value::<RequestError>(form).expect("a request error"),
            error
        );
        assert_eq!(
            error.to_string(),
            "the request was not read: missing field `text`"
        );
    }
}

mod stream_messages {
    use super::*;

    fn snapshot() -> Snapshot<NoteState> {
        Snapshot {
            run: RUN,
            revision: Revision::new(41),
            state: NoteState {
                notes: vec!["first".to_owned()],
            },
        }
    }

    fn assert_form(message: &NoteMessage, form: serde_json::Value) {
        assert_eq!(
            serde_json::to_value(message).expect("a message has a form"),
            form
        );
        assert_eq!(
            &serde_json::from_value::<NoteMessage>(form).expect("a message"),
            message
        );
    }

    #[test]
    fn a_snapshot_names_the_run_and_the_revision_of_the_whole_state() {
        assert_form(
            &StreamMessage::Snapshot(snapshot()),
            json!({
                "message": "snapshot",
                "run": "9f86d081884c7d65",
                "revision": 41,
                "state": { "notes": ["first"] },
            }),
        );
    }

    #[test]
    fn a_change_holds_the_change_of_the_feature_with_its_revision() {
        assert_form(
            &StreamMessage::Change(Change {
                revision: Revision::new(42),
                change: NoteChange::NoteAdded {
                    name: "second".to_owned(),
                },
            }),
            json!({
                "message": "change",
                "revision": 42,
                "change": { "change": "note-added", "name": "second" },
            }),
        );
    }

    #[test]
    fn a_resync_is_a_snapshot_under_its_own_name() {
        assert_form(
            &StreamMessage::Resync(snapshot()),
            json!({
                "message": "resync",
                "run": "9f86d081884c7d65",
                "revision": 41,
                "state": { "notes": ["first"] },
            }),
        );
    }

    #[test]
    fn a_client_ignores_a_key_it_does_not_know() {
        let newer = json!({
            "message": "change",
            "revision": 42,
            "origin": "a newer daemon",
            "change": { "change": "note-added", "name": "second" },
        });

        let message: NoteMessage = serde_json::from_value(newer).expect("a message");

        assert!(
            matches!(message, StreamMessage::Change(Change { revision, .. }) if revision == Revision::new(42))
        );
    }

    #[test]
    fn a_message_that_the_client_does_not_know_is_unreadable() {
        let newer = json!({ "message": "presence", "revision": 42 });

        assert!(serde_json::from_value::<NoteMessage>(newer).is_err());
    }

    #[test]
    fn a_run_is_sixteen_hex_digits() {
        let unreadable = json!({ "message": "snapshot", "run": "run-1", "revision": 41, "state": { "notes": [] } });

        let error = serde_json::from_value::<NoteMessage>(unreadable).expect_err("no run ID");

        assert!(
            error
                .to_string()
                .contains("a run ID is 16 lowercase hex digits"),
            "{error}"
        );
    }
}

mod subjects {
    use super::*;

    type NoteTextMessage = StreamMessage<<Note as Subject>::State, <Note as Subject>::Change>;

    fn name() -> NoteName {
        NoteName {
            folder: "work/today".to_owned(),
            name: "first & last".to_owned(),
        }
    }

    #[test]
    fn a_name_travels_as_a_query_with_a_key_for_each_field() {
        let query = serde_urlencoded::to_string(name()).expect("a name has a query form");

        assert_eq!(query, "folder=work%2Ftoday&name=first+%26+last");
        assert_eq!(
            serde_urlencoded::from_str::<NoteName>(&query).expect("a name"),
            name()
        );
    }

    #[test]
    fn a_query_that_lacks_a_field_is_no_name() {
        assert!(serde_urlencoded::from_str::<NoteName>("name=first").is_err());
    }

    #[test]
    fn the_stream_of_a_subject_carries_the_messages_of_a_live_stream() {
        let snapshot = json!({
            "message": "snapshot",
            "run": "9f86d081884c7d65",
            "revision": 3,
            "state": { "text": "some text" },
        });
        let change = json!({
            "message": "change",
            "revision": 4,
            "change": { "change": "text-changed", "text": "another text" },
        });

        assert_eq!(
            serde_json::from_value::<NoteTextMessage>(snapshot).expect("a message"),
            StreamMessage::Snapshot(Snapshot {
                run: RUN,
                revision: Revision::new(3),
                state: NoteText {
                    text: "some text".to_owned()
                },
            })
        );
        assert_eq!(
            serde_json::from_value::<NoteTextMessage>(change).expect("a message"),
            StreamMessage::Change(Change {
                revision: Revision::new(4),
                change: NoteTextChange::TextChanged {
                    text: "another text".to_owned()
                },
            })
        );
    }

    #[test]
    fn a_subject_that_is_not_known_closes_with_a_code_of_the_application() {
        assert_eq!(SUBJECT_NOT_KNOWN, 4404);
        assert!((4000..5000).contains(&SUBJECT_NOT_KNOWN));
    }
}

mod bytes {
    use super::*;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Paper {
        columns: u16,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "reason", rename_all = "kebab-case")]
    enum LineEnd {
        SwitchedOff,
    }

    #[test]
    fn a_follower_says_how_it_looks_at_the_subject() {
        let json = json!({ "message": "view", "view": { "columns": 80 } });
        let message = FollowerMessage::View {
            view: Paper { columns: 80 },
        };

        assert_eq!(serde_json::to_value(&message).expect("a form"), json);
        assert_eq!(
            serde_json::from_value::<FollowerMessage<Paper>>(json).expect("a message"),
            message
        );
    }

    #[test]
    fn the_end_of_the_bytes_says_why() {
        let json = json!({ "message": "ended", "end": { "reason": "switched-off" } });
        let message = AttachMessage::Ended {
            end: LineEnd::SwitchedOff,
        };

        assert_eq!(serde_json::to_value(&message).expect("a form"), json);
        assert_eq!(
            serde_json::from_value::<AttachMessage<LineEnd>>(json).expect("a message"),
            message
        );
    }
}
