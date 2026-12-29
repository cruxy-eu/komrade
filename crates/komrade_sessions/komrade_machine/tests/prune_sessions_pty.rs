//! Tests for PTY integration in pruning.

mod common;

use komrade_machine::SessionOnMachine;
use komrade_session::AskedBy;

use common::TempRepo;
use komrade_machine::StartSessionOpts;

#[tokio::test]
async fn prune_connects_to_pty_for_kill() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("stale pty session", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let expected = result.session.pty();

    // Somebody deletes it, and the repository is still next to it.
    std::fs::remove_dir_all(&result.session.path).expect("Failed to remove worktree dir");

    client
        .forget_gone(std::slice::from_ref(&result.session.id), AskedBy::Me)
        .await
        .expect("Failed to prune sessions");

    client.pty().unwrap().assert_connected(&expected);
}
