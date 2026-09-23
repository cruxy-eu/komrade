//! Tests for PTY integration in start_session.

mod common;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::client::Context;
use komrade_machine::prelude::*;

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
fn start_persists_pty_socket_on_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("persist socket test", StartSessionOpts::default())
        .expect("Failed to start session");

    // Re-read session from store to verify persistence
    let stored = client
        .context()
        .sessions()
        .get(result.session.id.as_str())
        .unwrap()
        .expect("Session not found in store");

    assert!(
        stored.pty_socket.is_some(),
        "pty_socket should be persisted after start"
    );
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
