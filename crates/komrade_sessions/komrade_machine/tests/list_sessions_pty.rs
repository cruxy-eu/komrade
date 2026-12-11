//! Tests for PTY liveness check in list_sessions.

mod common;

use komrade_machine::SessionOnMachine;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::client::ListSessionsOpts;

#[tokio::test]
async fn list_shows_pty_up_for_live_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    client
        .start_session("live pty", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let entries = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list");

    assert_eq!(entries.len(), 1);
    let pty_check = entries[0]
        .checks
        .iter()
        .find(|c| c.check_id == "pty")
        .expect("pty check should exist");

    assert_eq!(
        pty_check.value,
        komrade_machine::status::StatusValue::Text("up".to_string())
    );
}

#[tokio::test]
async fn list_shows_pty_down_for_dead_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("dead pty", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    // Kill the PTY
    client.pty().unwrap().mark_dead(&result.session.pty());

    let entries = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list");

    assert_eq!(entries.len(), 1);
    let pty_check = entries[0]
        .checks
        .iter()
        .find(|c| c.check_id == "pty")
        .expect("pty check should exist");

    assert_eq!(
        pty_check.value,
        komrade_machine::status::StatusValue::Text("down".to_string())
    );
}
