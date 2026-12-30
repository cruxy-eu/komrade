//! The form of what travels between the client and the daemon, and what an answer or a frame means.
//!
//! The transport moves text, and this module says what the text is.

use exn::{Exn, ResultExt};
use komrade_control_api::{
    AttachMessage, ByteSubject, Feature, FollowerMessage, Operation, OperationRequest,
    RequestError, SUBJECT_NOT_KNOWN, StreamMessage, Subject,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{SendError, StreamError, SubjectStreamError};

/// The host of every URL. The client reaches the daemon over its socket, and resolves no name.
const HOST: &str = "komrade";

/// The URL that takes every operation of `feature`, with a `POST`.
pub(crate) fn operations_url(feature: &str) -> String {
    format!("http://{HOST}/api/{feature}/operations")
}

/// The URL of the live stream of `feature`, which a `GET` upgrades to a WebSocket.
pub(crate) fn stream_url(feature: &str) -> String {
    format!("ws://{HOST}/api/{feature}/stream")
}

/// The URL of the stream of the subject of the kind `S` that `name` names, which a `GET` upgrades to a WebSocket.
pub(crate) fn subject_stream_url<S: Subject>(name: &S::Name) -> String {
    subject_url::<S::Feature>(S::KIND, "stream", name)
}

/// The URL of the bytes of the subject of the kind `S` that `name` names, which a `GET` upgrades to a WebSocket.
pub(crate) fn subject_bytes_url<S: ByteSubject>(name: &S::Name) -> String {
    subject_url::<S::Feature>(S::KIND, "bytes", name)
}

/// The URL of `what` of the subject of the kind `kind` that `name` names. The name is the query.
fn subject_url<F: Feature>(kind: &str, what: &str, name: &impl Serialize) -> String {
    let query =
        serde_urlencoded::to_string(name).expect("every name of a subject has a query form");
    format!(
        "ws://{HOST}/api/{feature}/subjects/{kind}/{what}?{query}",
        feature = F::NAME,
    )
}

/// The content type of every request and every answer.
pub(crate) const JSON: &str = "application/json";

/// The body of the request that asks `operation`.
pub(crate) fn request_body<O: Operation>(operation: &O) -> String {
    serde_json::to_string(&OperationRequest::new(operation))
        .expect("every operation has a JSON form")
}

/// The status of an answer, whose body is the answer of the operation.
const ANSWERED: u16 = 200;
/// The status of a refusal, whose body is the error of the operation.
const REFUSED: u16 = 422;
/// The status of a request that the daemon could not read, whose body is a [`RequestError`].
const NOT_READ: u16 = 400;
/// The status of a request whose token does not hold, whose body is a [`RequestError`].
pub(crate) const NOT_PROVEN: u16 = 401;
/// The status of a stream that is not for who asks.
pub(crate) const NOT_ALLOWED: u16 = 403;
/// The status of an operation or a feature that the daemon does not serve.
pub(crate) const NOT_SERVED: u16 = 501;
/// The status of a feature that is mounted and is not running, and of a token that cannot be checked now.
pub(crate) const UNAVAILABLE: u16 = 503;

/// The status that the daemon answered with is none of the control plane.
#[derive(Debug, thiserror::Error)]
#[error("the daemon answered with the status {status}: {body}")]
struct OtherStatus {
    status: u16,
    body: String,
}

/// Reads what the daemon answered to `O`: its answer or its error, or why the daemon did not take the request.
pub(crate) fn read_reply<O: Operation>(
    status: u16,
    body: &str,
) -> exn::Result<Result<O::Answer, O::Error>, SendError> {
    match status {
        ANSWERED => serde_json::from_str(body)
            .map(Ok)
            .or_raise(|| SendError::Unreadable),
        REFUSED => serde_json::from_str(body)
            .map(Err)
            .or_raise(|| SendError::Unreadable),
        NOT_SERVED => Err(Exn::new(SendError::NotServed {
            feature: <O::Feature as Feature>::NAME,
            operation: O::NAME,
        })),
        UNAVAILABLE => Err(Exn::new(SendError::Unavailable {
            feature: <O::Feature as Feature>::NAME,
        })),
        NOT_READ => match serde_json::from_str(body).or_raise(|| SendError::Unreadable)? {
            RequestError::Unreadable { reason } => Err(Exn::new(SendError::NotRead { reason })),
            _ => Err(Exn::new(SendError::Unreadable)),
        },
        NOT_PROVEN => match serde_json::from_str(body).or_raise(|| SendError::Unreadable)? {
            RequestError::NotProven { reason } => Err(Exn::new(SendError::NotProven { reason })),
            _ => Err(Exn::new(SendError::Unreadable)),
        },
        status => Err(Exn::new(OtherStatus {
            status,
            body: body.to_owned(),
        })
        .raise(SendError::Unreadable)),
    }
}

/// Why a stream ended, in the words of its kind: the stream of a feature, or the one of a subject.
pub(crate) trait StreamEnd: std::error::Error + Clone + Send + Sync + 'static {
    /// Nothing listens.
    fn unreachable() -> Self;
    /// The stream did not open in time, or it broke without a close frame.
    fn unanswered() -> Self;
    /// The daemon and the client do not read each other.
    fn unreadable() -> Self;
    /// The daemon sent a message above the limit of the client.
    fn too_large() -> Self;
    /// The token of the client does not hold.
    fn not_proven() -> Self;
    /// What the stream carries is not for who asks.
    fn not_allowed() -> Self;
    /// The daemon closed the stream with `code`, and said why in `reason`.
    fn closed(code: u16, reason: &str) -> Self;
}

/// The code of the close frame of a daemon that stops.
const GOING_AWAY: u16 = 1001;
/// The code of the close frame of a daemon that could not read what the client sent.
const PROTOCOL_ERROR: u16 = 1002;

impl StreamEnd for StreamError {
    fn unreachable() -> Self {
        Self::Unreachable
    }

    fn unanswered() -> Self {
        Self::Unanswered
    }

    fn unreadable() -> Self {
        Self::Unreadable
    }

    fn too_large() -> Self {
        Self::TooLarge
    }

    fn not_proven() -> Self {
        Self::NotProven
    }

    fn not_allowed() -> Self {
        Self::NotAllowed
    }

    fn closed(code: u16, reason: &str) -> Self {
        match code {
            GOING_AWAY => Self::Stopped,
            _ => Self::Closed {
                reason: reason.to_owned(),
            },
        }
    }
}

impl StreamEnd for SubjectStreamError {
    fn unreachable() -> Self {
        Self::Unreachable
    }

    fn unanswered() -> Self {
        Self::Unreachable
    }

    fn unreadable() -> Self {
        Self::Unreadable
    }

    fn too_large() -> Self {
        Self::TooLarge
    }

    fn not_proven() -> Self {
        Self::NotProven
    }

    fn not_allowed() -> Self {
        Self::NotAllowed
    }

    fn closed(code: u16, reason: &str) -> Self {
        match code {
            GOING_AWAY => Self::Stopped,
            SUBJECT_NOT_KNOWN => Self::NotKnown,
            PROTOCOL_ERROR => Self::Unreadable,
            _ => Self::Closed {
                reason: reason.to_owned(),
            },
        }
    }
}

/// Reads one message of a live stream, of a feature or of a subject.
pub(crate) fn read_message<State: DeserializeOwned, Change: DeserializeOwned, E: StreamEnd>(
    text: &str,
) -> exn::Result<StreamMessage<State, Change>, E> {
    serde_json::from_str(text).or_raise(E::unreadable)
}

/// The text frame that says how a follower looks at the bytes of a subject from now on.
pub(crate) fn view_message<V: Serialize>(view: &V) -> String {
    serde_json::to_string(&FollowerMessage::View { view }).expect("every view has a JSON form")
}

/// Reads the text frame that says why a subject has no more bytes.
pub(crate) fn read_end<End: DeserializeOwned, E: StreamEnd>(text: &str) -> exn::Result<End, E> {
    let AttachMessage::Ended { end } = serde_json::from_str(text).or_raise(E::unreadable)?;
    Ok(end)
}

#[cfg(test)]
mod tests {
    use komrade_control_api::{AnyOperation, Revision};
    use serde::{Deserialize, Serialize};

    use super::*;

    struct Notes;

    impl Feature for Notes {
        const NAME: &'static str = "notes";
        type Operation = NoteOperation;
        type State = Vec<String>;
        type Change = String;
    }

    /// What a server reads. The client only writes operations, so nothing here reads one.
    #[derive(Deserialize)]
    #[serde(tag = "operation", rename_all = "kebab-case")]
    #[expect(dead_code, reason = "the client writes operations, and reads none")]
    enum NoteOperation {
        AddNote(AddNote),
    }

    impl AnyOperation for NoteOperation {
        const NAMES: &'static [&'static str] = &[AddNote::NAME];
    }

    #[derive(Debug, Serialize, Deserialize)]
    struct AddNote {
        name: String,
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

    #[test]
    fn an_answer_is_read_as_the_answer_of_the_operation() {
        let reply = read_reply::<AddNote>(ANSWERED, "42").expect("an answer of the daemon");

        assert_eq!(reply, Ok(Revision::new(42)));
    }

    #[test]
    fn a_refusal_is_read_as_the_error_of_the_operation() {
        let reply = read_reply::<AddNote>(REFUSED, r#"{ "error": "taken", "name": "first" }"#)
            .expect("an answer of the daemon");

        assert_eq!(
            reply,
            Err(AddNoteError::Taken {
                name: "first".to_owned()
            })
        );
    }

    #[test]
    fn an_answer_of_another_form_is_unreadable() {
        let error = read_reply::<AddNote>(ANSWERED, r#"{ "added": true }"#)
            .expect_err("no answer of add-note");

        assert_eq!(*error, SendError::Unreadable);
    }

    #[test]
    fn an_operation_that_the_daemon_does_not_serve_is_named() {
        let body = r#"{ "error": "not-served", "feature": "notes", "operation": "add-note" }"#;

        let error = read_reply::<AddNote>(NOT_SERVED, body).expect_err("not served");

        assert_eq!(
            *error,
            SendError::NotServed {
                feature: "notes",
                operation: "add-note"
            }
        );
    }

    #[test]
    fn a_token_that_does_not_hold_is_told_with_why() {
        let body = r#"{ "error": "not-proven", "reason": "this session ended" }"#;

        let error = read_reply::<AddNote>(NOT_PROVEN, body).expect_err("not proven");

        assert_eq!(
            *error,
            SendError::NotProven {
                reason: "this session ended".to_owned()
            }
        );
    }

    #[test]
    fn a_feature_that_is_not_running_is_named() {
        let body = r#"{ "error": "unavailable", "feature": "notes" }"#;

        let error = read_reply::<AddNote>(UNAVAILABLE, body).expect_err("unavailable");

        assert_eq!(*error, SendError::Unavailable { feature: "notes" });
    }

    #[test]
    fn a_request_that_the_daemon_did_not_read_says_why() {
        let body = r#"{ "error": "unreadable", "reason": "missing field `name`" }"#;

        let error = read_reply::<AddNote>(NOT_READ, body).expect_err("not read");

        assert_eq!(
            *error,
            SendError::NotRead {
                reason: "missing field `name`".to_owned()
            }
        );
    }

    #[test]
    fn another_status_is_unreadable() {
        let error = read_reply::<AddNote>(404, "not found").expect_err("no answer of add-note");

        assert_eq!(*error, SendError::Unreadable);
    }

    #[test]
    fn a_stream_that_the_daemon_closes_as_it_stops_says_so() {
        assert_eq!(
            StreamError::closed(1001, "the daemon stops"),
            StreamError::Stopped
        );
        assert_eq!(
            StreamError::closed(1011, "no snapshot"),
            StreamError::Closed {
                reason: "no snapshot".to_owned()
            }
        );
        assert_eq!(
            SubjectStreamError::closed(1001, "the daemon stops"),
            SubjectStreamError::Stopped
        );
        assert_eq!(
            SubjectStreamError::closed(1011, "no snapshot"),
            SubjectStreamError::Closed {
                reason: "no snapshot".to_owned()
            }
        );
    }

    #[test]
    fn a_stream_of_a_subject_that_the_feature_does_not_know_says_so() {
        let reason = "the feature does not know the subject";

        assert_eq!(
            SubjectStreamError::closed(SUBJECT_NOT_KNOWN, reason),
            SubjectStreamError::NotKnown
        );
        // The stream of a feature has no subject, so the code means nothing there.
        assert_eq!(
            StreamError::closed(SUBJECT_NOT_KNOWN, reason),
            StreamError::Closed {
                reason: reason.to_owned()
            }
        );
    }

    #[test]
    fn the_urls_name_the_feature() {
        assert_eq!(
            operations_url(Notes::NAME),
            "http://komrade/api/notes/operations"
        );
        assert_eq!(stream_url(Notes::NAME), "ws://komrade/api/notes/stream");
    }

    /// One note, as a subject of the feature.
    struct Note;

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
    struct NoteName {
        folder: String,
        name: String,
    }

    impl Subject for Note {
        type Feature = Notes;
        const KIND: &'static str = "note";
        type Name = NoteName;
        type State = String;
        type Change = String;
    }

    #[test]
    fn the_url_of_a_subject_names_its_kind_and_carries_its_name_as_the_query() {
        let name = NoteName {
            folder: "work/today".to_owned(),
            name: "first & last".to_owned(),
        };

        assert_eq!(
            subject_stream_url::<Note>(&name),
            "ws://komrade/api/notes/subjects/note/stream?folder=work%2Ftoday&name=first+%26+last"
        );
    }

    /// The page of one note, as a subject with bytes.
    struct Page;

    impl ByteSubject for Page {
        type Feature = Notes;
        const KIND: &'static str = "page";
        type Name = NoteName;
        type View = u16;
        type End = String;
    }

    #[test]
    fn the_bytes_of_a_subject_have_a_url_of_their_own() {
        let name = NoteName {
            folder: "work".to_owned(),
            name: "first".to_owned(),
        };

        assert_eq!(
            subject_bytes_url::<Page>(&name),
            "ws://komrade/api/notes/subjects/page/bytes?folder=work&name=first"
        );
    }

    #[test]
    fn a_stream_that_the_daemon_could_not_read_says_so() {
        assert_eq!(
            SubjectStreamError::closed(1002, "the daemon cannot read what the client sent"),
            SubjectStreamError::Unreadable
        );
    }
}
