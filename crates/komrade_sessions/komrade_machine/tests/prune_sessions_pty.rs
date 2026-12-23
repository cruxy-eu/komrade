//! Tests for PTY integration in prune_sessions.

mod common;

use komrade_machine::SessionOnMachine;

use common::TempRepo;
use komrade_machine::{PruneSessionsOpts, StartSessionOpts};

#[tokio::test]
async fn prune_connects_to_pty_for_kill() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("stale pty session", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let expected = result.session.pty();

    // Something is left next to it, as next to a worktree that somebody deleted.
    std::fs::create_dir(repo.worktrees_dir.join("other")).expect("Failed to create a directory");
    // Simulate external deletion to make session stale
    std::fs::remove_dir_all(&result.session.path).expect("Failed to remove worktree dir");

    client
        .prune_sessions(PruneSessionsOpts::default())
        .await
        .expect("Failed to prune sessions");

    client.pty().unwrap().assert_connected(&expected);
}
