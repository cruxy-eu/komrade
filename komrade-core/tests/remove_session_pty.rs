//! Tests for PTY integration in remove_session.

mod common;

use common::TempRepo;
use komrade_core::StartSessionOpts;
use komrade_core::client::RemoveSessionOpts;
use komrade_pty::MockPtyCall;

#[test]
fn rm_connects_to_pty_for_kill() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("test pty rm", StartSessionOpts::default())
        .unwrap();

    let expected_socket = start_result.session.pty_socket();

    client
        .remove_session(
            start_result.session.short_id(),
            RemoveSessionOpts::default().force(true),
        )
        .unwrap();

    let pty = client.pty().expect("pty should be available");
    let connect_calls: Vec<_> = pty
        .calls()
        .iter()
        .filter_map(|c| match c {
            MockPtyCall::Connect { socket } => Some(socket.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(connect_calls.len(), 1);
    assert_eq!(connect_calls[0], expected_socket);
}
