//! Tests for starting sessions.

mod common;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::config::{BranchConfig, OnConflict};

#[tokio::test]
async fn creates_worktree() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("add user authentication", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    assert!(
        result.session.path.exists(),
        "Worktree directory should exist at {:?}",
        result.session.path
    );

    let git_path = result.session.path.join(".git");
    assert!(
        git_path.exists(),
        ".git should exist in worktree at {:?}",
        git_path
    );
}

#[tokio::test]
async fn creates_branch() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("fix api bug", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    assert!(
        repo.branch_exists(&result.session.branch),
        "Branch '{}' should exist in repository",
        result.session.branch
    );
}

#[tokio::test]
async fn with_explicit_branch() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session(
            "custom work",
            StartSessionOpts::default().branch("custom/my-feature"),
        )
        .await
        .expect("Failed to start session");

    assert_eq!(result.session.branch, "custom/my-feature");
    assert!(repo.branch_exists("custom/my-feature"));
}

#[tokio::test]
async fn branch_conflict_suffix() {
    let repo = TempRepo::new();
    let client = repo
        .client()
        .branch_config(BranchConfig {
            on_conflict: OnConflict::Suffix,
            ..BranchConfig::default()
        })
        .build();

    let result1 = client
        .start_session("work 1", StartSessionOpts::default().branch("test-branch"))
        .await
        .expect("Failed to start session 1");
    assert_eq!(result1.session.branch, "test-branch");

    let result2 = client
        .start_session("work 2", StartSessionOpts::default().branch("test-branch"))
        .await
        .expect("Failed to start session 2");
    assert_eq!(result2.session.branch, "test-branch-2");

    let result3 = client
        .start_session("work 3", StartSessionOpts::default().branch("test-branch"))
        .await
        .expect("Failed to start session 3");
    assert_eq!(result3.session.branch, "test-branch-3");

    assert!(repo.branch_exists("test-branch"));
    assert!(repo.branch_exists("test-branch-2"));
    assert!(repo.branch_exists("test-branch-3"));
}

#[tokio::test]
async fn multiple_sessions() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result1 = client
        .start_session("fix bug 1", StartSessionOpts::default())
        .await
        .expect("Failed to start session 1");

    let result2 = client
        .start_session("fix bug 2", StartSessionOpts::default())
        .await
        .expect("Failed to start session 2");

    let result3 = client
        .start_session("fix bug 3", StartSessionOpts::default())
        .await
        .expect("Failed to start session 3");

    assert!(result1.session.path.exists());
    assert!(result2.session.path.exists());
    assert!(result3.session.path.exists());

    assert!(repo.branch_exists(&result1.session.branch));
    assert!(repo.branch_exists(&result2.session.branch));
    assert!(repo.branch_exists(&result3.session.branch));

    assert_ne!(result1.session.branch, result2.session.branch);
    assert_ne!(result2.session.branch, result3.session.branch);
    assert_ne!(result1.session.branch, result3.session.branch);
}
