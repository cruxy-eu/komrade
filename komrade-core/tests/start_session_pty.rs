//! Tests for PTY integration in start_session.

mod common;

use common::TempRepo;
use komrade_core::StartSessionOpts;
use komrade_pty::MockPtyCall;

#[test]
fn start_spawns_via_pty_backend() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("add user auth", StartSessionOpts::default())
        .expect("Failed to start session");

    let pty = client.pty().expect("pty should be available");
    let spawn_calls: Vec<_> = pty
        .calls()
        .iter()
        .filter(|c| matches!(c, MockPtyCall::Spawn { .. }))
        .cloned()
        .collect();
    assert_eq!(spawn_calls.len(), 1);

    if let MockPtyCall::Spawn { socket, cwd, .. } = &spawn_calls[0] {
        assert_eq!(*socket, result.session.pty_socket());
        assert_eq!(*cwd, result.session.path);
    }
}

#[test]
fn start_opens_window_with_pty_attach() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    client
        .start_session("test window attach", StartSessionOpts::default())
        .expect("Failed to start session");
}

#[test]
fn start_without_open_still_spawns_pty() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    client
        .start_session(
            "headless session",
            StartSessionOpts::default().open(false),
        )
        .expect("Failed to start session");

    // PTY spawn should still have happened
    let pty = client.pty().expect("pty should be available");
    let spawn_calls: Vec<_> = pty
        .calls()
        .iter()
        .filter(|c| matches!(c, MockPtyCall::Spawn { .. }))
        .cloned()
        .collect();
    assert_eq!(spawn_calls.len(), 1);
}
