//! Tests for PTY integration in remove_session.

mod common;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::client::RemoveSessionOpts;

#[test]
fn rm_connects_to_pty_for_kill() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("test pty rm", StartSessionOpts::default())
        .unwrap();

    let expected_socket = start_result.session.resolve_pty_socket();

    client
        .remove_session(
            start_result.session.short_id(),
            RemoveSessionOpts::default().force(true),
        )
        .unwrap();

    client.pty().unwrap().assert_connected(&expected_socket);
}
