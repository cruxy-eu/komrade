//! Tests for opening/finding sessions.

mod common;

use common::TempRepo;
use komrade_core::client::OpenSessionOpts;
use komrade_core::StartSessionOpts;


#[test]
fn open_by_id() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("feature to open", StartSessionOpts::default())
        .expect("Failed to start session");

    let session_id = start_result.session.id.clone();

    let open_result = client
        .open_session(session_id.as_str(), OpenSessionOpts::default())
        .expect("Failed to open session");

    assert_eq!(open_result.session.id, session_id);
    assert_eq!(open_result.session.prompt, "feature to open");
}

#[test]
fn find_by_branch() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session(
            "find by branch test",
            StartSessionOpts::default().branch("findme/unique-branch"),
        )
        .expect("Failed to start session");

    let open_result = client
        .open_session("unique-branch", OpenSessionOpts::default())
        .expect("Failed to open session by branch");

    assert_eq!(open_result.session.id, start_result.session.id);
}
