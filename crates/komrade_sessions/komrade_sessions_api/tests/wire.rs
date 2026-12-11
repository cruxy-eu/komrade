//! The JSON of every operation and every message of the sessions, fixed.

use std::collections::BTreeSet;

use komrade_control_api::{AnyOperation, Operation, OperationRequest};
use komrade_kernel::SessionId;
use komrade_sessions_api::{Fleet, OpenSession, OpenSessionError, Opened, SessionsOperation};
use serde_json::json;

const SESSION: &str = "a1b2c3d4";

/// The name of the operation that `operation` is. A new operation does not compile until it is named here.
fn name(operation: &SessionsOperation) -> &'static str {
    match operation {
        SessionsOperation::OpenSession(_) => OpenSession::NAME,
    }
}

#[test]
fn every_operation_reads_as_its_variant_and_every_variant_is_named() {
    let every_operation = [(
        OpenSession::NAME,
        serde_json::to_string(&OperationRequest::new(&OpenSession {
            id: SessionId::from(SESSION),
        }))
        .unwrap(),
    )];

    for (sent, body) in &every_operation {
        let read: SessionsOperation = serde_json::from_str(body).unwrap();
        assert_eq!(name(&read), *sent);
    }
    let sent: BTreeSet<&str> = every_operation.iter().map(|(name, _)| *name).collect();
    assert_eq!(sent, SessionsOperation::NAMES.iter().copied().collect());
}

#[test]
fn open_session_names_the_session_by_its_id() {
    let open = OpenSession {
        id: SessionId::from(SESSION),
    };

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&open)).unwrap(),
        json!({ "operation": "open-session", "id": SESSION })
    );
}

#[test]
fn open_session_answers_what_it_did() {
    let answers = [
        (Opened::Shown, json!("shown")),
        (Opened::Started, json!("started")),
    ];

    for (answer, written) in answers {
        assert_eq!(serde_json::to_value(answer).unwrap(), written);
        assert_eq!(serde_json::from_value::<Opened>(written).unwrap(), answer);
    }
}

#[test]
fn every_error_of_open_session_is_named_by_its_error_key() {
    let errors = [
        (OpenSessionError::UnknownSession, "unknown-session"),
        (OpenSessionError::WorktreeGone, "worktree-gone"),
        (OpenSessionError::NotStarted, "not-started"),
        (OpenSessionError::StartedNotKept, "started-not-kept"),
        (OpenSessionError::NoTerminal, "no-terminal"),
    ];

    for (error, named) in errors {
        let written = json!({ "error": named });
        assert_eq!(serde_json::to_value(error).unwrap(), written);
        assert_eq!(
            serde_json::from_value::<OpenSessionError>(written).unwrap(),
            error
        );
    }
}

#[test]
fn the_fleet_holds_nothing_yet() {
    assert_eq!(serde_json::to_value(Fleet::default()).unwrap(), json!({}));
    assert_eq!(
        serde_json::from_value::<Fleet>(json!({})).unwrap(),
        Fleet {}
    );
}
