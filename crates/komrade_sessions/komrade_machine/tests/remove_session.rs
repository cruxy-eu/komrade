//! Tests for removing sessions.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::TempRepo;
use komrade_machine::{RemoveSessionError, RemoveSessionOpts, StartSessionOpts};

#[tokio::test]
async fn deletes_worktree() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("temporary work", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let worktree_path = result.session.path.clone();
    let session_id = result.session.id.clone();

    assert!(worktree_path.exists());

    let worktrees_before = repo.list_worktrees();
    assert!(worktrees_before.len() >= 2);

    client
        .remove_session(
            session_id.as_str(),
            RemoveSessionOpts::default().force(true),
        )
        .await
        .expect("Failed to remove session");

    assert!(!worktree_path.exists());
}

#[tokio::test]
async fn force_remove_succeeds_when_worktree_broken() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("broken worktree", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let worktree_path = result.session.path.clone();
    let session_id = result.session.id.clone();

    // Break the worktree by removing its .git file so git no longer recognizes it
    let dot_git = worktree_path.join(".git");
    std::fs::remove_file(&dot_git).expect("Failed to remove .git file");

    // Force remove should succeed despite broken worktree
    client
        .remove_session(
            session_id.as_str(),
            RemoveSessionOpts::default().force(true),
        )
        .await
        .expect("Force remove should succeed for broken worktree");

    // Worktree directory should be cleaned up
    assert!(!worktree_path.exists());
}

fn git(dir: &Path, args: &[&str]) {
    let identity = ["-c", "user.name=test", "-c", "user.email=test@example.com"];
    // A submodule that is a directory of this machine is refused otherwise.
    let local = ["-c", "protocol.file.allow=always"];
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(identity)
        .args(local)
        .args(args)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

/// Starts a session with a worktree of its own, has `work` done there, and removes it without force. Answers where the
/// worktree is, and how it went.
async fn removed_after(
    repo: &TempRepo,
    work: impl FnOnce(&Path),
) -> (PathBuf, Result<(), RemoveSessionError>) {
    let client = repo.client().build();
    let started = client
        .start_session("some work", StartSessionOpts::default())
        .await
        .expect("it starts");
    let worktree = started.session.path.clone();
    work(&worktree);
    let removed = client
        .remove_session(started.session.id.as_str(), RemoveSessionOpts::default())
        .await;
    (worktree, removed.map(|_| ()))
}

#[tokio::test]
async fn a_worktree_in_an_ignored_directory_keeps_the_one_around_it() {
    let repo = TempRepo::new();
    std::fs::write(repo.path.join(".gitignore"), ".agents\n").unwrap();
    git(&repo.path, &["add", ".gitignore"]);
    git(&repo.path, &["commit", "--quiet", "-m", "ignore"]);
    let nested = Path::new(".agents/nested");

    let (worktree, removed) = removed_after(&repo, |worktree| {
        git(
            worktree,
            &[
                "worktree",
                "add",
                "--quiet",
                "-b",
                "nested",
                ".agents/nested",
            ],
        );
        std::fs::write(worktree.join(nested).join("work"), "mine").unwrap();
    })
    .await;

    let is_named = matches!(
        &removed,
        Err(RemoveSessionError::HoldsRepository { repository }) if *repository == worktree.join(nested)
    );
    assert!(is_named, "{removed:?}");
    assert!(worktree.join(nested).join("work").exists());
}

#[tokio::test]
async fn commits_that_no_branch_has_keep_their_worktree() {
    let repo = TempRepo::new();

    let (worktree, removed) = removed_after(&repo, |worktree| {
        git(worktree, &["switch", "--quiet", "--detach"]);
        git(
            worktree,
            &["commit", "--quiet", "--allow-empty", "-m", "nowhere else"],
        );
    })
    .await;

    assert!(
        matches!(removed, Err(RemoveSessionError::UnpushedCommits)),
        "{removed:?}"
    );
    assert!(worktree.exists());
}

#[tokio::test]
async fn a_worktree_goes_when_its_commits_are_on_a_branch_that_stays() {
    let repo = TempRepo::new();

    let (worktree, removed) = removed_after(&repo, |worktree| {
        git(
            worktree,
            &["commit", "--quiet", "--allow-empty", "-m", "on its branch"],
        );
        git(worktree, &["switch", "--quiet", "--detach"]);
    })
    .await;

    assert!(removed.is_ok(), "{removed:?}");
    assert!(!worktree.exists());
}

#[tokio::test]
async fn a_new_file_keeps_its_worktree_also_when_git_is_told_not_to_show_it() {
    let repo = TempRepo::new();
    git(&repo.path, &["config", "status.showUntrackedFiles", "no"]);

    let (worktree, removed) = removed_after(&repo, |worktree| {
        std::fs::write(worktree.join("new"), "mine").unwrap();
    })
    .await;

    assert!(
        matches!(removed, Err(RemoveSessionError::UncommittedChanges)),
        "{removed:?}"
    );
    assert!(worktree.join("new").exists());
}

/// Adds a submodule to `repo`, and answers what checks it out in a worktree and does `then` in it.
fn with_submodule(repo: &TempRepo, then: impl FnOnce(&Path)) -> impl FnOnce(&Path) {
    let library = repo.path.with_file_name("library");
    std::fs::create_dir_all(&library).unwrap();
    git(&library, &["init", "--quiet"]);
    std::fs::write(library.join("code"), "one").unwrap();
    git(&library, &["add", "code"]);
    git(&library, &["commit", "--quiet", "-m", "one"]);
    let library = library.display().to_string();
    git(
        &repo.path,
        &["submodule", "--quiet", "add", &library, "library"],
    );
    git(&repo.path, &["commit", "--quiet", "-m", "a submodule"]);
    |worktree| {
        git(worktree, &["submodule", "--quiet", "update", "--init"]);
        then(&worktree.join("library"));
    }
}

#[tokio::test]
async fn a_stash_in_a_submodule_keeps_the_worktree() {
    let repo = TempRepo::new();
    let work = with_submodule(&repo, |submodule| {
        std::fs::write(submodule.join("code"), "two").unwrap();
        git(submodule, &["stash", "--quiet"]);
    });

    let (worktree, removed) = removed_after(&repo, work).await;

    assert!(removed.is_err(), "{removed:?}");
    assert!(worktree.join("library/code").exists());
}

#[tokio::test]
async fn a_worktree_with_a_submodule_goes_when_nothing_is_lost_with_it() {
    let repo = TempRepo::new();
    let work = with_submodule(&repo, |_| {});

    let (worktree, removed) = removed_after(&repo, work).await;

    assert!(removed.is_ok(), "{removed:?}");
    assert!(!worktree.exists());
}
