//! The local branches of a repository with the commit each is at, read with gitoxide in a bare clone,
//! as a checkout's clone is.

use komrade_git::{BranchHead, BranchHeadsError, GitBackend, GitoxideBackend};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

/// When the commits of the repository were made: 2026-11-28T09:14:02Z.
const COMMITTED_AT: i64 = 1_795_857_242;
const COMMITTED_AT_TEXT: &str = "2026-11-28T09:14:02Z";

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("GIT_AUTHOR_DATE", COMMITTED_AT_TEXT)
        .env("GIT_COMMITTER_DATE", COMMITTED_AT_TEXT)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?} failed");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn every_local_branch_of_a_bare_clone_is_listed_with_its_commit_and_when_it_was_committed() {
    let root = tempfile::tempdir().unwrap();
    let work = root.path().join("work");
    std::fs::create_dir(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["commit", "-q", "--allow-empty", "-m", "start"]);
    git(&work, &["switch", "-q", "-c", "feature/one"]);
    git(&work, &["commit", "-q", "--allow-empty", "-m", "a step"]);
    let main = git(&work, &["rev-parse", "main"]);
    let feature = git(&work, &["rev-parse", "feature/one"]);
    let bare = root.path().join("widgets.git");
    git(
        root.path(),
        &["clone", "-q", "--bare", "work", "widgets.git"],
    );

    let backend = GitoxideBackend::open(Some(&bare), HashMap::new()).unwrap();
    let mut heads = backend.branch_heads().unwrap();
    heads.sort_by(|one, other| one.branch.cmp(&other.branch));

    assert_eq!(
        heads,
        [
            BranchHead {
                branch: "feature/one".to_owned(),
                commit: feature,
                committed_at: COMMITTED_AT,
            },
            BranchHead {
                branch: "main".to_owned(),
                commit: main,
                committed_at: COMMITTED_AT,
            },
        ]
    );
}

#[test]
fn a_backend_in_no_repository_lists_no_branch() {
    let backend = GitoxideBackend::without_repository();

    let error = backend.branch_heads().expect_err("no repository");

    assert_eq!(*error, BranchHeadsError::Failed);
}
