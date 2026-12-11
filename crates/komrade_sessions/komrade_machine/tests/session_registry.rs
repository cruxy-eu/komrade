//! Tests for session registry persistence.

mod common;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::client::ListSessionsOpts;

#[tokio::test]
async fn sessions_are_persisted() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("add logging", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let session_id = result.session.id.clone();

    let sessions = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list sessions");

    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].session.id, session_id);
    assert_eq!(sessions[0].session.prompt, "add logging");
}

#[tokio::test]
async fn multiple_sessions_tracked() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    client
        .start_session("fix bug 1", StartSessionOpts::default())
        .await
        .expect("Failed to start session 1");

    client
        .start_session("fix bug 2", StartSessionOpts::default())
        .await
        .expect("Failed to start session 2");

    client
        .start_session("fix bug 3", StartSessionOpts::default())
        .await
        .expect("Failed to start session 3");

    let sessions = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list sessions");

    assert_eq!(sessions.len(), 3);
}
