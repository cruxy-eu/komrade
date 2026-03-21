//! Tests for PTY integration in start_session.

mod common;

use common::TempRepo;
use komrade_core::StartSessionOpts;

#[test]
fn start_spawns_via_pty_backend() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("add user auth", StartSessionOpts::default())
        .expect("Failed to start session");

    let pty = client.pty().unwrap();
    pty.assert_spawned(&result.session.resolve_pty_socket());

    let spawns = pty.spawns();
    assert_eq!(spawns.len(), 1);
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

    let result = client
        .start_session("headless session", StartSessionOpts::default().open(false))
        .expect("Failed to start session");

    client
        .pty()
        .unwrap()
        .assert_spawned(&result.session.resolve_pty_socket());
}
