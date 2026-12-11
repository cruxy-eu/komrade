//! Tests for session owners and windows inside a session.

mod common;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_pty::{PtyBackend, PtyWindow, WindowState};

#[test]
fn starting_again_with_the_same_owner_returns_the_existing_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let first = client
        .start_session(
            "fix the login bug",
            StartSessionOpts::default().owner("issue/42"),
        )
        .expect("Failed to start session");
    assert!(first.created);

    let again = client
        .start_session(
            "fix the login bug",
            StartSessionOpts::default().owner("issue/42"),
        )
        .expect("Failed to start session");
    assert!(!again.created);
    assert_eq!(again.session.id, first.session.id);
    assert_eq!(client.pty().unwrap().spawns().len(), 1);

    let found = client.find_session_by_owner("issue/42").unwrap();
    assert_eq!(found.map(|s| s.id), Some(first.session.id));
    assert!(client.find_session_by_owner("issue/7").unwrap().is_none());
}

#[test]
fn a_command_runs_in_a_window_and_reports_its_exit() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let session = client
        .start_session("run tests", StartSessionOpts::default())
        .expect("Failed to start session")
        .session;

    client
        .run_in_session(&session, "testing", "cargo test")
        .unwrap();
    client
        .pty()
        .unwrap()
        .set_window_state(&session.pty_name(), "testing", WindowState::Exited(0));
    client
        .rename_session_window(&session, "testing", "testing-1")
        .unwrap();

    assert_eq!(
        client.session_windows(&session).unwrap(),
        vec![PtyWindow {
            name: "testing-1".into(),
            state: WindowState::Exited(0),
        }]
    );

    client.kill_session_window(&session, "testing-1").unwrap();
    assert!(client.session_windows(&session).unwrap().is_empty());
}

#[test]
fn running_in_a_gone_session_restarts_it_first() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let session = client
        .start_session("restart me", StartSessionOpts::default())
        .expect("Failed to start session")
        .session;
    client.pty().unwrap().mark_dead(&session.pty_name());
    assert!(client.session_windows(&session).unwrap().is_empty());

    client.run_in_session(&session, "coding", "claude").unwrap();

    assert_eq!(client.pty().unwrap().spawns().len(), 2);
}

#[test]
fn an_orphaned_session_keeps_running_without_its_owner() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let session = client
        .start_session(
            "fix the login bug",
            StartSessionOpts::default().owner("issue/42"),
        )
        .expect("Failed to start session")
        .session;

    let orphaned = client.orphan_session(&session).unwrap();

    assert_eq!(orphaned.owner, None);
    assert!(client.find_session_by_owner("issue/42").unwrap().is_none());
    assert!(client.pty().unwrap().connect(&session.pty_name()).is_ok());
}
