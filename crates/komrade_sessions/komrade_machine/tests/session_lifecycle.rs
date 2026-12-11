//! Tests for full session lifecycle.

mod common;

use common::TempRepo;
use komrade_machine::client::ListSessionsOpts;
use komrade_machine::{RemoveSessionOpts, StartSessionOpts};

#[tokio::test]
async fn start_list_remove() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    // Start
    let start_result = client
        .start_session("implement feature x", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let session_id = start_result.session.id.clone();
    let worktree_path = start_result.session.path.clone();

    // List
    let sessions = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list sessions");
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].session.id, session_id);

    // Remove
    client
        .remove_session(
            session_id.as_str(),
            RemoveSessionOpts::default().force(true),
        )
        .await
        .expect("Failed to remove session");

    // Verify cleanup
    assert!(!worktree_path.exists());

    let sessions = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list sessions");
    assert!(sessions.is_empty());
}
