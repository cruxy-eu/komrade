//! Tests for removing worktrees that have no session.

mod common;

use common::TempRepo;
use komrade_machine::{Caller, RemoveWorktreeError, RemoveWorktreeOpts, StartInDirectoryOpts};
use komrade_session::Place;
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

#[tokio::test]
async fn removes_a_clean_worktree_and_keeps_its_branch() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let path = add_worktree(&repo, "spare");

    client
        .remove_worktree(&path, RemoveWorktreeOpts::default())
        .await
        .expect("Failed to remove worktree");

    assert!(!path.exists());
    assert!(repo.branch_exists("spare"));
}

#[tokio::test]
async fn refuses_a_worktree_with_uncommitted_changes() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let path = add_worktree(&repo, "dirty");
    std::fs::write(path.join("notes.txt"), "work in progress").unwrap();

    let err = client
        .remove_worktree(&path, RemoveWorktreeOpts::default())
        .await
        .unwrap_err();

    assert!(matches!(&*err, RemoveWorktreeError::UncommittedChanges));
    assert!(path.exists());
}

#[tokio::test]
async fn force_removes_a_worktree_with_uncommitted_changes() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let path = add_worktree(&repo, "dirty");
    std::fs::write(path.join("notes.txt"), "work in progress").unwrap();

    client
        .remove_worktree(&path, RemoveWorktreeOpts::default().force(true))
        .await
        .expect("Failed to force remove worktree");

    assert!(!path.exists());
    assert!(repo.branch_exists("dirty"));
}

#[tokio::test]
async fn refuses_a_clone_even_when_forced() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let err = client
        .remove_worktree(&repo.path, RemoveWorktreeOpts::default().force(true))
        .await
        .unwrap_err();

    assert!(matches!(&*err, RemoveWorktreeError::Clone), "{err:?}");
    assert!(repo.path.exists());
}

/// Add a worktree called `name` whose submodule `lib` is checked out.
/// Returns the worktree's path.
fn add_worktree_with_submodule(repo: &TempRepo, name: &str) -> PathBuf {
    let library = TempRepo::new();
    let git = |dir: &std::path::Path, args: &[&str]| {
        let status = Command::new("git")
            .args(["-c", "protocol.file.allow=always"])
            .args(args)
            .current_dir(dir)
            .status()
            .expect("Failed to run git");
        assert!(status.success(), "git {args:?} failed");
    };
    let library_path = library.path.to_string_lossy().into_owned();
    git(
        &repo.path,
        &["submodule", "--quiet", "add", &library_path, "lib"],
    );
    git(&repo.path, &["commit", "--quiet", "-m", "Add lib"]);
    let path = add_worktree(repo, name);
    git(&path, &["submodule", "--quiet", "update", "--init"]);
    // The submodule was cloned from `library`, which may go now.
    path
}

#[tokio::test]
async fn removes_a_clean_worktree_with_submodules() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let path = add_worktree_with_submodule(&repo, "with-lib");

    client
        .remove_worktree(&path, RemoveWorktreeOpts::default())
        .await
        .expect("Failed to remove worktree");

    assert!(!path.exists());
}

#[tokio::test]
async fn refuses_a_worktree_whose_submodule_has_unpushed_commits() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let path = add_worktree_with_submodule(&repo, "lib-work");
    let commit = |dir: &std::path::Path, message: &str| {
        let status = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(["commit", "--quiet", "--all", "-m", message])
            .current_dir(dir)
            .status()
            .unwrap();
        assert!(status.success());
    };
    std::fs::write(path.join("lib/README.md"), "local work\n").unwrap();
    commit(&path.join("lib"), "Work in lib");
    commit(&path, "Use the work in lib");

    let err = client
        .remove_worktree(&path, RemoveWorktreeOpts::default())
        .await
        .unwrap_err();

    assert!(
        matches!(&*err, RemoveWorktreeError::WorktreeFailed(reason) if reason.contains("not pushed")),
        "{err:?}"
    );
    assert!(path.join("lib/README.md").exists());
}

#[tokio::test]
async fn refuses_a_worktree_with_changes_in_a_submodule_that_git_ignores() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let path = add_worktree_with_submodule(&repo, "ignored-lib");
    let status = Command::new("git")
        .args(["config", "submodule.lib.ignore", "all"])
        .current_dir(&path)
        .status()
        .expect("Failed to run git config");
    assert!(status.success());
    std::fs::write(path.join("lib/README.md"), "local work\n").unwrap();

    let err = client
        .remove_worktree(&path, RemoveWorktreeOpts::default())
        .await
        .unwrap_err();

    assert!(
        matches!(&*err, RemoveWorktreeError::UncommittedChanges),
        "{err:?}"
    );
    assert!(path.join("lib/README.md").exists());
}

#[tokio::test]
async fn refuses_while_a_session_that_was_handed_a_directory_in_it_lives_there() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let path = add_worktree(&repo, "spare");
    let directory = path.join("docs");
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

    let err = client
        .remove_worktree(&path, RemoveWorktreeOpts::default().force(true))
        .await
        .unwrap_err();

    assert_eq!(
        err.to_string(),
        "Sessions live in the worktree: `notes`; end them first"
    );
    assert!(directory.is_dir());

    client
        .end_session(guest.id, Caller::Elsewhere)
        .await
        .unwrap();
    client
        .remove_worktree(&path, RemoveWorktreeOpts::default().force(true))
        .await
        .unwrap();
    assert!(!path.exists());
}
