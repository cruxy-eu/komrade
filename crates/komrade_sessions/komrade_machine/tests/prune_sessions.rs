//! Tests for pruning stale sessions.

mod common;

use komrade_machine::SessionOnMachine;

use common::TempRepo;
use komrade_machine::client::ListSessionsOpts;
use komrade_machine::{PruneSessionsOpts, StartSessionOpts};

#[tokio::test]
async fn removes_stale_sessions() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("work that will become stale", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let worktree_path = result.session.path.clone();
    let session_id = result.session.id.clone();

    // Something is left next to it, as next to a worktree that somebody deleted.
    std::fs::create_dir(repo.worktrees_dir.join("other")).expect("Failed to create a directory");
    // Simulate external deletion
    std::fs::remove_dir_all(&worktree_path).expect("Failed to remove worktree dir");

    let sessions = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list sessions");
    assert_eq!(sessions.len(), 1);
    assert!(sessions[0].session.is_stale());

    let prune_result = client
        .prune_sessions(PruneSessionsOpts::default())
        .await
        .expect("Failed to prune sessions");

    assert_eq!(prune_result.sessions.len(), 1);
    assert_eq!(prune_result.sessions[0].id, session_id);

    let sessions = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list sessions");
    assert!(sessions.is_empty());
}

#[tokio::test]
async fn a_session_whose_disk_may_be_missing_is_not_pruned() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("work on another disk", StartSessionOpts::default())
        .await
        .expect("Failed to start session")
        .session;

    // What a disk leaves behind that is not mounted: an empty directory.
    std::fs::remove_dir_all(&started.path).expect("Failed to remove worktree dir");
    let pruned = client
        .prune_sessions(PruneSessionsOpts::default())
        .await
        .expect("Failed to prune sessions");

    assert!(pruned.sessions.is_empty());
    let left = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list sessions");
    assert_eq!(left.len(), 1);
}
