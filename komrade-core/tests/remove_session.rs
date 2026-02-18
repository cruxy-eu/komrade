//! Tests for removing sessions.

mod common;

use common::TempRepo;
use komrade_core::{RemoveSessionOpts, StartSessionOpts};

#[test]
fn deletes_worktree() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("temporary work", StartSessionOpts::default())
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
        .expect("Failed to remove session");

    assert!(!worktree_path.exists());
}
