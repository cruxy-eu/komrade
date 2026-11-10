//! Tests for removing worktrees that have no session.

mod common;

use common::TempRepo;
use komrade_machine::RemoveWorktreeError;
use std::path::PathBuf;
use std::process::Command;

fn add_worktree(repo: &TempRepo, name: &str) -> PathBuf {
    let path = repo.worktrees_dir.join(name);
    let status = Command::new("git")
        .args(["worktree", "add", "--quiet", "-b", name])
        .arg(&path)
        .current_dir(&repo.path)
        .status()
        .expect("Failed to run git worktree add");
    assert!(status.success());
    path
}

#[test]
fn removes_a_clean_worktree_and_keeps_its_branch() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let path = add_worktree(&repo, "spare");

    client
        .remove_worktree(&path)
        .expect("Failed to remove worktree");

    assert!(!path.exists());
    assert!(repo.branch_exists("spare"));
}

#[test]
fn refuses_a_worktree_with_uncommitted_changes() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let path = add_worktree(&repo, "dirty");
    std::fs::write(path.join("notes.txt"), "work in progress").unwrap();

    let err = client.remove_worktree(&path).unwrap_err();

    assert!(matches!(&*err, RemoveWorktreeError::UncommittedChanges));
    assert!(path.exists());
}

#[test]
fn refuses_the_main_worktree() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let err = client.remove_worktree(&repo.path).unwrap_err();

    assert!(matches!(&*err, RemoveWorktreeError::WorktreeFailed(_)));
    assert!(repo.path.exists());
}
