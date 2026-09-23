//! Tests for PTY integration in prune_sessions.

mod common;

use common::TempRepo;
use komrade_machine::{PruneSessionsOpts, StartSessionOpts};

#[test]
fn prune_connects_to_pty_for_kill() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("stale pty session", StartSessionOpts::default())
        .expect("Failed to start session");

    let expected_socket = result.session.resolve_pty_socket();

    // Simulate external deletion to make session stale
    std::fs::remove_dir_all(&result.session.path).expect("Failed to remove worktree dir");

    client
        .prune_sessions(PruneSessionsOpts::default())
        .expect("Failed to prune sessions");

    client.pty().unwrap().assert_connected(&expected_socket);
}
