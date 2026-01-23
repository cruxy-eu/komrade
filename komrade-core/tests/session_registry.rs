//! Tests for session registry persistence.

mod common;

use common::TempRepo;
use komrade_core::session::ListOpts;
use komrade_core::StartSessionOpts;
use tempfile::tempdir;

#[test]
fn persisted_across_client_restart() {
    let repo = TempRepo::new();
    let registry_dir = tempdir().unwrap();
    let client = repo.client(registry_dir.path()).build();

    let result = client
        .start_session("add logging", StartSessionOpts::default())
        .expect("Failed to start session");

    let session_id = result.session.id.clone();

    // New client with same registry
    let client2 = repo.client(registry_dir.path()).build();

    let sessions = client2
        .list_sessions(ListOpts::new())
        .expect("Failed to list sessions");

    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, session_id);
    assert_eq!(sessions[0].prompt, "add logging");
}

#[test]
fn multiple_sessions_tracked() {
    let repo = TempRepo::new();
    let registry_dir = tempdir().unwrap();
    let client = repo.client(registry_dir.path()).build();

    client
        .start_session("fix bug 1", StartSessionOpts::default())
        .expect("Failed to start session 1");

    client
        .start_session("fix bug 2", StartSessionOpts::default())
        .expect("Failed to start session 2");

    client
        .start_session("fix bug 3", StartSessionOpts::default())
        .expect("Failed to start session 3");

    let sessions = client
        .list_sessions(ListOpts::new())
        .expect("Failed to list sessions");

    assert_eq!(sessions.len(), 3);
}
