use komrade_git::{GitBackend, GitoxideBackend, Worktree};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?} failed");
}

#[test]
fn lists_the_main_and_linked_worktrees_with_their_branches() {
    let root = tempfile::tempdir().unwrap();
    let main = root.path().join("main");
    std::fs::create_dir(&main).unwrap();
    git(&main, &["init", "-q", "-b", "main"]);
    git(&main, &["commit", "-q", "--allow-empty", "-m", "init"]);
    git(
        &main,
        &["worktree", "add", "-q", "-b", "feat/a", "../feat-a"],
    );

    let backend = GitoxideBackend::open(Some(&main), HashMap::new()).unwrap();
    let mut worktrees = backend.list_worktrees().unwrap();
    worktrees.sort_by(|a, b| a.path.cmp(&b.path));

    let canonical = |name: &str| root.path().join(name).canonicalize().unwrap();
    assert_eq!(
        worktrees,
        vec![
            Worktree {
                path: canonical("feat-a"),
                branch: Some("feat/a".to_string()),
            },
            Worktree {
                path: canonical("main"),
                branch: Some("main".to_string()),
            },
        ]
    );
}

#[test]
fn a_bare_repository_lists_only_linked_worktrees() {
    let root = tempfile::tempdir().unwrap();
    let seed = root.path().join("seed");
    std::fs::create_dir(&seed).unwrap();
    git(&seed, &["init", "-q", "-b", "main"]);
    git(&seed, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let bare = root.path().join(".bare");
    git(root.path(), &["clone", "-q", "--bare", "seed", ".bare"]);
    git(&bare, &["worktree", "add", "-q", "../main", "main"]);
    git(&bare, &["worktree", "add", "-q", "--detach", "../spike"]);

    let backend = GitoxideBackend::open(Some(&root.path().join("main")), HashMap::new()).unwrap();
    let mut worktrees = backend.list_worktrees().unwrap();
    worktrees.sort_by(|a, b| a.path.cmp(&b.path));

    let canonical = |name: &str| root.path().join(name).canonicalize().unwrap();
    assert_eq!(
        worktrees,
        vec![
            Worktree {
                path: canonical("main"),
                branch: Some("main".to_string()),
            },
            Worktree {
                path: canonical("spike"),
                branch: None,
            },
        ]
    );
}

#[test]
fn a_repository_without_commits_is_on_the_branch_its_head_names() {
    let root = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "-q", "-b", "main"]);

    let backend = GitoxideBackend::open(Some(&root.path().to_path_buf()), HashMap::new()).unwrap();

    assert_eq!(
        backend.list_worktrees().unwrap(),
        vec![Worktree {
            path: root.path().canonicalize().unwrap(),
            branch: Some("main".to_string()),
        }]
    );
}
