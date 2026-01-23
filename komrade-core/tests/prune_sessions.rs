//! Tests for pruning stale sessions.

mod common;

use common::TempRepo;
use komrade_core::session::ListOpts;
use komrade_core::{PruneSessionsOpts, StartSessionOpts};
use tempfile::tempdir;

#[test]
fn removes_stale_sessions() {
    let repo = TempRepo::new();
    let registry_dir = tempdir().unwrap();
    let client = repo.client(registry_dir.path()).build();

    let result = client
        .start_session("work that will become stale", StartSessionOpts::default())
        .expect("Failed to start session");

    let worktree_path = result.session.path.clone();
    let session_id = result.session.id.clone();

    // Simulate external deletion
    std::fs::remove_dir_all(&worktree_path).expect("Failed to remove worktree dir");

    let sessions = client
        .list_sessions(ListOpts::new().include_stale(true))
        .expect("Failed to list sessions");
    assert_eq!(sessions.len(), 1);
    assert!(sessions[0].is_stale());

    let prune_result = client
        .prune_sessions(PruneSessionsOpts::default())
        .expect("Failed to prune sessions");

    assert_eq!(prune_result.sessions.len(), 1);
    assert_eq!(prune_result.sessions[0].id, session_id);

    let sessions = client
        .list_sessions(ListOpts::new().include_stale(true))
        .expect("Failed to list sessions");
    assert!(sessions.is_empty());
}
