//! Tests for removing a repository's own clone.

mod common;

use common::TempRepo;
use komrade_machine::{Caller, RemoveCloneError, StartInDirectoryOpts};
use komrade_session::Place;
use std::process::Command;

#[tokio::test]
async fn removes_the_whole_clone_with_its_git_directory_and_its_work() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    std::fs::write(repo.path.join("notes.txt"), "work in progress").unwrap();

    client
        .remove_clone(&repo.path)
        .await
        .expect("Failed to remove the clone");

    assert!(!repo.path.exists());
}

#[tokio::test]
async fn refuses_a_linked_worktree() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let path = repo.worktrees_dir.join("spare");
    let status = Command::new("git")
        .args(["worktree", "add", "--quiet", "-b", "spare"])
        .arg(&path)
        .current_dir(&repo.path)
        .status()
        .expect("Failed to run git worktree add");
    assert!(status.success());

    let err = client.remove_clone(&path).await.unwrap_err();

    assert!(matches!(&*err, RemoveCloneError::NotAClone), "{err:?}");
    assert!(path.exists());
    assert!(repo.path.exists());
}

#[tokio::test]
async fn refuses_while_a_session_that_was_handed_a_directory_in_it_lives_there() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let directory = repo.path.join("docs");
    std::fs::create_dir(&directory).unwrap();
    let guest = client
        .start_in_directory(StartInDirectoryOpts {
            directory: directory.clone(),
            place: Place::Free,
            name: Some("notes".parse().unwrap()),
            prompt: None,
        })
        .await
        .unwrap()
        .session;

    let err = client.remove_clone(&repo.path).await.unwrap_err();

    assert_eq!(
        err.to_string(),
        "Sessions live in the clone: `notes`; end them first"
    );
    assert!(directory.is_dir());

    client
        .end_session(guest.id, Caller::Elsewhere)
        .await
        .unwrap();
    client.remove_clone(&repo.path).await.unwrap();
    assert!(!repo.path.exists());
}
