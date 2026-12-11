//! Tests for removing a repository's own clone.

mod common;

use common::TempRepo;
use komrade_machine::RemoveCloneError;
use std::process::Command;

#[test]
fn removes_the_whole_clone_with_its_git_directory_and_its_work() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    std::fs::write(repo.path.join("notes.txt"), "work in progress").unwrap();

    client
        .remove_clone(&repo.path)
        .expect("Failed to remove the clone");

    assert!(!repo.path.exists());
}

#[test]
fn refuses_a_linked_worktree() {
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

    let err = client.remove_clone(&path).unwrap_err();

    assert!(matches!(&*err, RemoveCloneError::NotAClone), "{err:?}");
    assert!(path.exists());
    assert!(repo.path.exists());
}
