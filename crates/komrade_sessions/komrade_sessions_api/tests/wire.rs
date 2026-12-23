//! The JSON of every operation and every message of the sessions, fixed.

use std::collections::BTreeSet;

use komrade_control_api::{AnyOperation, Operation, OperationRequest};
use komrade_kernel::{Address, SessionId, SessionName};
use komrade_sessions_api::{
    EndSession, EndSessionError, OpenSession, OpenSessionError, Opened, Place, RenameSession,
    RenameSessionError, Session, SessionList, SessionListChange, SessionsOperation, StartSession,
    StartSessionError, Terminal, TerminalState,
};
use serde_json::json;

const SESSION: &str = "a1b2c3d4";

/// The name of the operation that `operation` is. A new operation does not compile until it is named here.
fn name(operation: &SessionsOperation) -> &'static str {
    match operation {
        SessionsOperation::StartSession(_) => StartSession::NAME,
        SessionsOperation::OpenSession(_) => OpenSession::NAME,
        SessionsOperation::RenameSession(_) => RenameSession::NAME,
        SessionsOperation::EndSession(_) => EndSession::NAME,
    }
}

fn name_of(session: &str) -> SessionName {
    SessionName::new(session).unwrap()
}

fn workspace(address: &str) -> Place {
    match address.parse() {
        Ok(Address::Workspace { workspace }) => Place::Workspace { workspace },
        other => panic!("`{address}` is no workspace: {other:?}"),
    }
}

#[test]
fn every_operation_reads_as_its_variant_and_every_variant_is_named() {
    let id = || SessionId::from(SESSION);
    let sent = [
        (
            StartSession::NAME,
            serde_json::to_string(&OperationRequest::new(&StartSession {
                directory: "/home/tom/notes".into(),
                place: None,
                name: None,
            })),
        ),
        (
            OpenSession::NAME,
            serde_json::to_string(&OperationRequest::new(&OpenSession { id: id() })),
        ),
        (
            RenameSession::NAME,
            serde_json::to_string(&OperationRequest::new(&RenameSession {
                id: id(),
                name: name_of("login"),
            })),
        ),
        (
            EndSession::NAME,
            serde_json::to_string(&OperationRequest::new(&EndSession { id: id() })),
        ),
    ];

    for (sent, body) in &sent {
        let read: SessionsOperation = serde_json::from_str(body.as_ref().unwrap()).unwrap();
        assert_eq!(name(&read), *sent);
    }
    let sent: BTreeSet<&str> = sent.iter().map(|(name, _)| *name).collect();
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
fn start_session_names_a_directory_and_what_else_is_known() {
    let plain = StartSession {
        directory: "/home/tom/notes".into(),
        place: None,
        name: None,
    };
    let placed = StartSession {
        directory: "/git/komrade/fix-inbox".into(),
        place: Some(workspace("komrade/fix-inbox")),
        name: Some(name_of("claude")),
    };

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&plain)).unwrap(),
        json!({ "operation": "start-session", "directory": "/home/tom/notes" })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&placed)).unwrap(),
        json!({
            "operation": "start-session",
            "directory": "/git/komrade/fix-inbox",
            "place": { "kind": "workspace", "workspace": "komrade/fix-inbox" },
            "name": "claude",
        })
    );
}

#[test]
fn rename_session_and_end_session_name_the_session_by_its_id() {
    let rename = RenameSession {
        id: SessionId::from(SESSION),
        name: name_of("login"),
    };
    let end = EndSession {
        id: SessionId::from(SESSION),
    };

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&rename)).unwrap(),
        json!({ "operation": "rename-session", "id": SESSION, "name": "login" })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&end)).unwrap(),
        json!({ "operation": "end-session", "id": SESSION })
    );
}

/// Checks that `error` is written as `written`, and read back.
fn is_written_as<E>(error: E, written: serde_json::Value)
where
    E: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    assert_eq!(serde_json::to_value(&error).unwrap(), written);
    assert_eq!(serde_json::from_value::<E>(written).unwrap(), error);
}

#[test]
fn every_other_error_is_named_by_its_error_key_and_says_what_it_is_about() {
    let reason = || "no server".to_owned();
    is_written_as(
        StartSessionError::DirectoryUnusable {
            directory: "/gone".into(),
            reason: reason(),
        },
        json!({ "error": "directory-unusable", "directory": "/gone", "reason": "no server" }),
    );
    is_written_as(
        StartSessionError::NotStarted { reason: reason() },
        json!({ "error": "not-started", "reason": "no server" }),
    );
    is_written_as(
        RenameSessionError::UnknownSession,
        json!({ "error": "unknown-session" }),
    );
    is_written_as(
        RenameSessionError::NameTaken {
            name: name_of("login"),
        },
        json!({ "error": "name-taken", "name": "login" }),
    );
    is_written_as(
        RenameSessionError::NotRenamed { reason: reason() },
        json!({ "error": "not-renamed", "reason": "no server" }),
    );
    is_written_as(
        EndSessionError::UnknownSession,
        json!({ "error": "unknown-session" }),
    );
    is_written_as(
        EndSessionError::NotEnded { reason: reason() },
        json!({ "error": "not-ended", "reason": "no server" }),
    );
}

fn list() -> SessionList {
    SessionList {
        sessions: vec![
            Session {
                id: SessionId::from(SESSION),
                place: workspace("komrade/fix-inbox"),
                name: "claude".to_owned(),
                terminal: "komrade/fix-inbox/claude".to_owned(),
                state: TerminalState::Live,
                directory: "/git/komrade/fix-inbox".into(),
            },
            Session {
                id: SessionId::from("e5f6a7b8"),
                place: Place::Free,
                name: "Notes_2".to_owned(),
                terminal: "Notes_2".to_owned(),
                state: TerminalState::Down,
                directory: "/home/tom/notes".into(),
            },
        ],
        terminals: vec![Terminal {
            name: "scratch".to_owned(),
            place: Place::Home {
                komrade: "yuri".parse().unwrap(),
            },
            directory: "/home/tom/yuri".into(),
        }],
    }
}

#[test]
fn the_list_says_where_each_session_lives_what_it_is_called_and_how_its_terminal_stands() {
    is_written_as(
        list(),
        json!({
            "sessions": [
                {
                    "id": SESSION,
                    "place": { "kind": "workspace", "workspace": "komrade/fix-inbox" },
                    "name": "claude",
                    "terminal": "komrade/fix-inbox/claude",
                    "state": "live",
                    "directory": "/git/komrade/fix-inbox",
                },
                {
                    "id": "e5f6a7b8",
                    "place": { "kind": "free" },
                    "name": "Notes_2",
                    "terminal": "Notes_2",
                    "state": "down",
                    "directory": "/home/tom/notes",
                },
            ],
            "terminals": [{
                "name": "scratch",
                "place": { "kind": "home", "komrade": "yuri" },
                "directory": "/home/tom/yuri",
            }],
        }),
    );
    is_written_as(TerminalState::Gone, json!("gone"));
    is_written_as(TerminalState::Unknown, json!("unknown"));
}

#[test]
fn the_empty_state_of_an_older_daemon_reads_as_no_session() {
    assert_eq!(
        serde_json::from_value::<SessionList>(json!({})).unwrap(),
        SessionList::default()
    );
}

#[test]
fn an_address_that_is_no_workspace_is_no_place_in_one() {
    let read = serde_json::from_value::<Place>(json!({ "kind": "workspace", "workspace": "yuri" }));

    assert!(read.unwrap_err().to_string().contains("is no workspace"));
}

#[test]
fn a_change_says_what_one_part_of_the_list_is_now() {
    let SessionList {
        mut sessions,
        terminals,
    } = list();
    is_written_as(
        SessionListChange::SessionChanged {
            session: sessions.remove(1),
        },
        json!({
            "change": "session-changed",
            "session": {
                "id": "e5f6a7b8",
                "place": { "kind": "free" },
                "name": "Notes_2",
                "terminal": "Notes_2",
                "state": "down",
                "directory": "/home/tom/notes",
            },
        }),
    );
    is_written_as(
        SessionListChange::SessionRemoved {
            id: SessionId::from(SESSION),
        },
        json!({ "change": "session-removed", "id": SESSION }),
    );
    is_written_as(
        SessionListChange::TerminalsChanged { terminals },
        json!({
            "change": "terminals-changed",
            "terminals": [{
                "name": "scratch",
                "place": { "kind": "home", "komrade": "yuri" },
                "directory": "/home/tom/yuri",
            }],
        }),
    );
}

#[test]
fn the_changes_from_one_list_to_another_make_it_that_list() {
    let earlier = list();
    let mut later = list();
    later.sessions[0].state = TerminalState::Down;
    later.sessions[1].id = SessionId::from("0099aabb");
    later.sessions.swap(0, 1);
    later.terminals.clear();

    let changes = earlier.changes_to(&later);
    let mut applied = earlier;
    for change in changes.clone() {
        applied.apply(change);
    }

    assert_eq!(changes.len(), 4);
    assert_eq!(applied, later);
    assert_eq!(later.changes_to(&later), []);
}
