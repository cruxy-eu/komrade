//! Tests for resolving a session's directory via `cd`.

mod common;

use common::TempRepo;
use komrade_core::StartSessionOpts;
use komrade_core::client::{CdSessionOpts, Context};
use komrade_core::prelude::{CdSessionError, SessionStore};

#[test]
fn cd_by_id_returns_worktree_path() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start = client
        .start_session("feature to cd into", StartSessionOpts::default())
        .expect("Failed to start session");

    let out = client
        .cd_session(start.session.id.as_str(), CdSessionOpts::default())
        .expect("Failed to resolve session directory");

    assert_eq!(out.session.id, start.session.id);
    assert_eq!(out.session.path, start.session.path);
}

#[test]
fn cd_by_branch() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start = client
        .start_session(
            "cd by branch test",
            StartSessionOpts::default().branch("findme/unique-branch"),
        )
        .expect("Failed to start session");

    let out = client
        .cd_session("unique-branch", CdSessionOpts::default())
        .expect("Failed to resolve session by branch");

    assert_eq!(out.session.id, start.session.id);
}

#[test]
fn cd_takes_first_match_when_multiple() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    // Two sessions whose prompts both contain "shared".
    client
        .start_session("shared alpha work", StartSessionOpts::default())
        .expect("Failed to start first session");
    client
        .start_session("shared beta work", StartSessionOpts::default())
        .expect("Failed to start second session");

    // Multiple sessions match "shared"; cd must not error and must return the
    // first match rather than complaining about ambiguity.
    let out = client
        .cd_session("shared", CdSessionOpts::default())
        .expect("cd should take the first match, not error on ambiguity");

    let matches = client
        .context()
        .sessions()
        .find("shared")
        .expect("find should succeed");
    assert!(matches.len() >= 2, "expected multiple matches");
    assert_eq!(out.session.id, matches[0].id, "should return first match");
}

#[test]
fn cd_not_found_errors() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let err = client
        .cd_session("nonexistent-session", CdSessionOpts::default())
        .expect_err("expected NotFound error");

    assert!(matches!(&*err, CdSessionError::NotFound(_)));
}

#[test]
fn cd_stale_session_errors() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    // Register a session pointing at a directory that does not exist.
    let session = komrade_core::prelude::Session::builder()
        .path(repo.path.join("gone"))
        .branch("stale-branch".to_string())
        .prompt("stale session")
        .build();
    client
        .context()
        .sessions()
        .save(&session)
        .expect("Failed to save session");

    let err = client
        .cd_session("stale-branch", CdSessionOpts::default())
        .expect_err("expected Stale error");

    assert!(matches!(&*err, CdSessionError::Stale(_)));
}
