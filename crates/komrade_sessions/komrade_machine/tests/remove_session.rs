//! Tests for removing sessions.

mod common;

use common::TempRepo;
use komrade_machine::{RemoveSessionOpts, StartSessionOpts};

#[tokio::test]
async fn deletes_worktree() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("temporary work", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let worktree_path = result.session.path.clone();
    let session_id = result.session.id.clone();

    assert!(worktree_path.exists());

    let worktrees_before = repo.list_worktrees();
    assert!(worktrees_before.len() >= 2);

    client
        .remove_session(
            session_id.as_str(),
            RemoveSessionOpts::default().force(true),
        )
        .await
        .expect("Failed to remove session");

    assert!(!worktree_path.exists());
}

#[tokio::test]
async fn force_remove_succeeds_when_worktree_broken() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("broken worktree", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let worktree_path = result.session.path.clone();
    let session_id = result.session.id.clone();

    // Break the worktree by removing its .git file so git no longer recognizes it
    let dot_git = worktree_path.join(".git");
    std::fs::remove_file(&dot_git).expect("Failed to remove .git file");

    // Force remove should succeed despite broken worktree
    client
        .remove_session(
            session_id.as_str(),
            RemoveSessionOpts::default().force(true),
        )
        .await
        .expect("Force remove should succeed for broken worktree");

    // Worktree directory should be cleaned up
    assert!(!worktree_path.exists());
}
