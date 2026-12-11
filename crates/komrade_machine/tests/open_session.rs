//! Tests for opening/finding sessions.

mod common;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::client::{Context, OpenMode, OpenSessionOpts};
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
fn open_switches_to_the_running_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let session = client
        .start_session("switch test", StartSessionOpts::default())
        .expect("Failed to start session")
        .session;

    let open_result = client
        .open_session(session.id.as_str(), OpenSessionOpts::default())
        .expect("Failed to open session");

    let pty = client.pty().unwrap();
    assert!(!open_result.restarted);
    assert_eq!(pty.switches(), vec![session.pty_name()]);
    assert!(pty.attaches().is_empty());
    assert_eq!(pty.spawns().len(), 1);
}

#[test]
fn open_in_attach_mode_attaches() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let session = client
        .start_session("attach test", StartSessionOpts::default())
        .expect("Failed to start session")
        .session;

    let opts = OpenSessionOpts {
        mode: OpenMode::Attach,
        ..OpenSessionOpts::default()
    };
    client
        .open_session(session.id.as_str(), opts)
        .expect("Failed to open session");

    let pty = client.pty().unwrap();
    assert_eq!(pty.attaches(), vec![session.pty_name()]);
    assert!(pty.switches().is_empty());
}

#[test]
fn open_restarts_a_session_that_is_gone() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let session = client
        .start_session("respawn test", StartSessionOpts::default())
        .expect("Failed to start session")
        .session;
    client.pty().unwrap().mark_dead(&session.pty_name());

    let open_result = client
        .open_session(session.id.as_str(), OpenSessionOpts::default())
        .expect("open should succeed by restarting");

    let pty = client.pty().unwrap();
    assert!(open_result.restarted);
    assert_eq!(pty.spawns(), vec![session.pty_name(), session.pty_name()]);
    assert_eq!(pty.switches(), vec![session.pty_name()]);

    let stored = client
        .context()
        .sessions()
        .get(session.id.as_str())
        .unwrap()
        .expect("Session should exist");
    assert_eq!(stored.pty_name, Some(session.pty_name()));
}

#[test]
fn open_without_pty_returns_error() {
    let repo = TempRepo::new();
    let client = repo.client().without_pty().build();

    let session = komrade_machine::prelude::Session::builder()
        .path(repo.path.clone())
        .branch("main".to_string())
        .prompt("no pty")
        .build();
    client
        .context()
        .sessions()
        .save(&session)
        .expect("Failed to save session");

    let result = client.open_session(session.id.as_str(), OpenSessionOpts::default());
    assert!(result.is_err());
}
