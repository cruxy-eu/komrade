//! Tests for opening/finding sessions.

mod common;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::client::{Context, OpenSessionAction, OpenSessionOpts};
use komrade_machine::prelude::SessionStore;

#[test]
fn open_by_id() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("feature to open", StartSessionOpts::default())
        .expect("Failed to start session");

    let session_id = start_result.session.id.clone();

    let open_result = client
        .open_session(session_id.as_str(), OpenSessionOpts::default())
        .expect("Failed to open session");

    assert_eq!(open_result.session.id, session_id);
    assert_eq!(open_result.session.prompt, "feature to open");
}

#[test]
fn find_by_branch() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session(
            "find by branch test",
            StartSessionOpts::default().branch("findme/unique-branch"),
        )
        .expect("Failed to start session");

    let open_result = client
        .open_session("unique-branch", OpenSessionOpts::default())
        .expect("Failed to open session by branch");

    assert_eq!(open_result.session.id, start_result.session.id);
}

#[test]
fn open_attaches_pty_to_window() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("pty attach test", StartSessionOpts::default())
        .expect("Failed to start session");

    let session = &start_result.session;
    let socket = session.resolve_pty_socket();

    let open_result = client
        .open_session(session.id.as_str(), OpenSessionOpts::default())
        .expect("Failed to open session");

    assert_eq!(open_result.action, OpenSessionAction::CreatedWindow);
    client.pty().unwrap().assert_connected(&socket);
}

#[test]
fn open_without_tmux_returns_attached_pty() {
    let repo = TempRepo::new();
    let client = repo.client().without_windows().build();

    // Start without opening a window (no tmux)
    let start_result = client
        .start_session("headless session", StartSessionOpts::default().open(false))
        .expect("Failed to start session");

    let open_result = client
        .open_session(start_result.session.id.as_str(), OpenSessionOpts::default())
        .expect("Failed to open session");

    assert_eq!(open_result.action, OpenSessionAction::AttachedPty);
}

#[test]
fn open_respawns_dead_pty() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("respawn test", StartSessionOpts::default())
        .expect("Failed to start session");

    let session = &start_result.session;
    client
        .pty()
        .unwrap()
        .mark_dead(&session.resolve_pty_socket());

    let open_result = client
        .open_session(session.id.as_str(), OpenSessionOpts::default())
        .expect("open should succeed by respawning");

    assert_eq!(client.pty().unwrap().spawns().len(), 2);

    let stored = client
        .context()
        .sessions()
        .get(open_result.session.id.as_str())
        .unwrap()
        .expect("Session should exist");
    assert!(stored.pty_socket.is_some());
}

#[test]
fn open_without_tmux_or_pty_returns_error() {
    let repo = TempRepo::new();
    let client = repo.client().without_windows().without_pty().build();

    // Manually register a session so we can test the windows/pty unavailable path
    let session = komrade_machine::prelude::Session::builder()
        .path(repo.path.clone())
        .branch("main".to_string())
        .prompt("no tmux no pty")
        .build();
    client
        .context()
        .sessions()
        .save(&session)
        .expect("Failed to save session");

    let result = client.open_session(session.id.as_str(), OpenSessionOpts::default());
    assert!(result.is_err());
}
