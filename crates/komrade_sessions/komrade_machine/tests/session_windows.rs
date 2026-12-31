//! Tests for session owners and windows inside a session.

mod common;

use komrade_machine::SessionOnMachine;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_pty::{PtyBackend, PtyWindow, WindowState};

#[tokio::test]
async fn starting_again_with_the_same_owner_returns_the_existing_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let first = client
        .start_session(
            "fix the login bug",
            StartSessionOpts::default().owner("issue/42"),
        )
        .await
        .expect("Failed to start session");
    assert!(first.created);

    let again = client
        .start_session(
            "fix the login bug",
            StartSessionOpts::default().owner("issue/42"),
        )
        .await
        .expect("Failed to start session");
    assert!(!again.created);
    assert_eq!(again.session.id, first.session.id);
    assert_eq!(client.pty().unwrap().spawns().len(), 1);

    let found = client
        .find_session_by_owner(&"issue/42".into())
        .await
        .unwrap();
    assert_eq!(found.map(|s| s.id), Some(first.session.id));
    assert!(
        client
            .find_session_by_owner(&"issue/7".into())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_command_runs_in_a_window_and_reports_its_exit() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let session = client
        .start_session("run tests", StartSessionOpts::default())
        .await
        .expect("Failed to start session")
        .session;

    client
        .run_in_session(&session, "testing", "cargo test")
        .unwrap();
    client
        .pty()
        .unwrap()
        .set_window_state(&session.pty(), "testing", WindowState::Exited(0));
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

#[tokio::test]
async fn a_session_whose_tmux_does_not_answer_is_not_taken_for_gone() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let session = client
        .start_session("run on", StartSessionOpts::default())
        .await
        .expect("Failed to start session")
        .session;
    client.pty().unwrap().fail_to_list("no answer");

    let windows = client.session_windows(&session);
    let ran = client.run_in_session(&session, "coding", "claude");

    assert!(windows.is_err(), "{windows:?}");
    assert!(ran.is_err());
    assert_eq!(client.pty().unwrap().spawns().len(), 1);
}

#[tokio::test]
async fn running_in_a_gone_session_restarts_it_first() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let session = client
        .start_session("restart me", StartSessionOpts::default())
        .await
        .expect("Failed to start session")
        .session;
    client.pty().unwrap().mark_dead(&session.pty());
    assert!(client.session_windows(&session).unwrap().is_empty());

    client.run_in_session(&session, "coding", "claude").unwrap();

    assert_eq!(client.pty().unwrap().spawns().len(), 2);
}

#[tokio::test]
async fn an_orphaned_session_keeps_running_without_its_owner() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let session = client
        .start_session(
            "fix the login bug",
            StartSessionOpts::default().owner("issue/42"),
        )
        .await
        .expect("Failed to start session")
        .session;

    let orphaned = client.orphan_session(&session).await.unwrap();

    assert_eq!(orphaned.owner, None);
    assert!(
        client
            .find_session_by_owner(&"issue/42".into())
            .await
            .unwrap()
            .is_none()
    );
    assert!(client.pty().unwrap().connect(&session.pty()).is_ok());
}
