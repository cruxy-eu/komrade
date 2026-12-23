//! Sessions that are started in a directory they are handed: named, renamed, and ended with the directory left alone.

mod common;

use common::{TempRepo, TestContext};
use komrade_machine::prelude::*;
use komrade_pty::PtyName;
use komrade_session::{Place, SessionName, TerminalState, WorkspaceAddress};
use std::collections::BTreeMap;

fn name(name: &str) -> SessionName {
    SessionName::new(name).unwrap()
}

fn notes(repo: &TempRepo) -> StartInDirectoryOpts {
    let directory = repo.worktrees_dir.join("notes");
    std::fs::create_dir_all(&directory).unwrap();
    StartInDirectoryOpts {
        directory,
        place: Place::Free,
        name: Some(name("notes")),
    }
}

async fn started(client: &Client<TestContext>, opts: StartInDirectoryOpts) -> Session {
    client.start_in_directory(opts).await.unwrap().session
}

#[tokio::test]
async fn a_session_starts_in_the_directory_and_no_worktree_is_made() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let session = started(&client, notes(&repo)).await;

    assert_eq!(client.pty().unwrap().spawns(), [PtyName::new("notes")]);
    assert_eq!(
        session.path,
        repo.worktrees_dir.join("notes").canonicalize().unwrap()
    );
    assert_eq!(repo.list_worktrees().len(), 1);
    let now = client.sessions_now().await.unwrap();
    assert_eq!(now.records(), std::slice::from_ref(&session));
    assert_eq!(now.state_of(&session), TerminalState::Live);
}

#[tokio::test]
async fn no_session_starts_in_a_directory_that_is_not_there_or_not_absolute() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    for directory in [
        repo.path.join("gone"),
        "relative".into(),
        repo.path.join("README.md"),
    ] {
        let refused = client
            .start_in_directory(StartInDirectoryOpts {
                directory,
                ..notes(&repo)
            })
            .await;
        assert!(matches!(
            refused,
            Err(StartInDirectoryError::DirectoryUnusable { .. })
        ));
    }
    assert!(client.pty().unwrap().spawns().is_empty());
}

#[tokio::test]
async fn a_running_session_is_renamed_with_its_terminal() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let session = started(&client, notes(&repo)).await;

    let renamed = client
        .rename_session(session.id.clone(), name("diary"))
        .await
        .unwrap()
        .session;

    let now = client.sessions_now().await.unwrap();
    assert_eq!(renamed.name, Some(name("diary")));
    assert_eq!(now.records(), std::slice::from_ref(&renamed));
    assert_eq!(now.state_of(&renamed), TerminalState::Live);
}

#[tokio::test]
async fn ending_or_removing_it_leaves_its_directory() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let ended = started(&client, notes(&repo)).await;
    client.end_session(ended.id).await.unwrap();
    let removed = started(&client, notes(&repo)).await;

    client
        .remove_session(
            removed.id.as_str(),
            RemoveSessionOpts::default().force(true),
        )
        .await
        .unwrap();

    assert!(removed.path.is_dir());
    assert!(client.sessions_now().await.unwrap().records().is_empty());
    assert!(
        client
            .pty()
            .unwrap()
            .connect(&PtyName::new("notes"))
            .is_err()
    );
}

#[tokio::test]
async fn ending_a_session_leaves_the_worktree_that_was_made_for_it() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("fix login", StartSessionOpts::default())
        .await
        .unwrap()
        .session;

    client.end_session(started.id).await.unwrap();

    assert!(started.path.is_dir());
}

#[tokio::test]
async fn a_renamed_session_still_goes_with_the_worktree_that_was_made_for_it() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("fix login", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    client
        .rename_session(started.id.clone(), name("login"))
        .await
        .unwrap();

    client
        .remove_session(
            started.id.as_str(),
            RemoveSessionOpts::default().force(true),
        )
        .await
        .unwrap();

    assert!(!started.path.exists());
}

#[tokio::test]
async fn a_worktree_is_not_removed_under_a_session_that_was_handed_a_directory_in_it() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let host = client
        .start_session("fix login", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    let directory = host.path.join("docs");
    std::fs::create_dir(&directory).unwrap();
    let guest = started(
        &client,
        StartInDirectoryOpts {
            directory,
            ..notes(&repo)
        },
    )
    .await;
    let force = || RemoveSessionOpts::default().force(true);

    let refused = client
        .remove_session(host.id.as_str(), force())
        .await
        .unwrap_err();

    assert_eq!(
        refused.to_string(),
        "other sessions live in its worktree: `notes`; end them first"
    );
    assert!(guest.path.is_dir());
    assert_eq!(client.sessions_now().await.unwrap().records().len(), 2);

    client
        .remove_session(guest.id.as_str(), force())
        .await
        .unwrap();
    client
        .remove_session(host.id.as_str(), force())
        .await
        .unwrap();
    assert!(!host.path.exists());
}

fn login() -> WorkspaceAddress {
    WorkspaceAddress {
        factory: "kp".parse().unwrap(),
        folders: Vec::new(),
        name: "login".parse().unwrap(),
    }
}

/// The session of a worktree that was made for it, which is adopted as the workspace [`login`] while it runs.
async fn adopted(client: &Client<TestContext>) -> Session {
    let started = client
        .start_session("fix login", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    let workspace = login();
    let places = BTreeMap::from([(started.path.clone(), Place::Workspace { workspace })]);
    client.state_places(places).await.unwrap();
    started
}

#[tokio::test]
async fn removing_the_session_of_an_adopted_worktree_leaves_the_worktree_also_for_another_process()
{
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = adopted(&client).await;
    let kept = client.sessions_now().await.unwrap().records()[0].clone();
    // The CLI, with no daemon: it reads the record, and knows no workspace.
    let cli = repo.client().build();
    cli.context().sessions().save(&kept).await.unwrap();
    std::fs::write(started.path.join("work.txt"), "not committed").unwrap();

    cli.remove_session(started.id.as_str(), RemoveSessionOpts::default())
        .await
        .unwrap();

    assert_eq!(
        kept.terminal(),
        started.terminal(),
        "a running one keeps its name"
    );
    assert!(started.path.join("work.txt").is_file());
    assert!(repo.list_worktrees().len() > 1);
    assert!(cli.sessions_now().await.unwrap().records().is_empty());
}

#[tokio::test]
async fn an_adopted_worktree_is_not_removed_under_its_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = adopted(&client).await;

    let refused = client
        .remove_worktree(&started.path, RemoveWorktreeOpts::default().force(true))
        .await
        .unwrap_err();

    assert!(matches!(
        &*refused,
        RemoveWorktreeError::SessionsInside { .. }
    ));
    assert!(started.path.is_dir());
}

#[tokio::test]
async fn every_session_of_a_workspace_ends_and_the_others_and_mine_go_on() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = adopted(&client).await;
    let second = started_in(&client, &started).await;
    let other = started_free(&client, &repo).await;
    let pty = client.pty().unwrap();
    pty.spawn_shell(&PtyName::new("Mine"), &started.path)
        .unwrap();

    let ended = client
        .end_all_of(login(), Some(&started.path))
        .await
        .unwrap();

    let ended: Vec<_> = ended.into_iter().map(|session| session.id).collect();
    assert_eq!(ended.len(), 2);
    assert!(ended.contains(&started.id) && ended.contains(&second.id));
    let mut alive: Vec<_> = pty.alive().unwrap().into_iter().map(|it| it.name).collect();
    alive.sort_by_key(|name| name.to_string());
    assert_eq!(alive, [PtyName::new("Mine"), PtyName::new("notes")]);
    assert_eq!(client.sessions_now().await.unwrap().records(), [other]);
    assert!(started.path.is_dir());
}

#[tokio::test]
async fn a_session_ends_with_a_workspace_that_was_adopted_before_anybody_stated_it() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("fix login", StartSessionOpts::default())
        .await
        .unwrap()
        .session;

    let nowhere = client.end_all_of(login(), None).await.unwrap();
    let ended = client
        .end_all_of(login(), Some(&started.path))
        .await
        .unwrap();

    assert!(nowhere.is_empty());
    assert_eq!(ended.len(), 1);
}

async fn started_in(client: &Client<TestContext>, host: &Session) -> Session {
    let opts = StartInDirectoryOpts {
        directory: host.path.clone(),
        place: Place::Free,
        name: Some(name("claude")),
    };
    let session = started(client, opts).await;
    assert_eq!(session.terminal().as_str(), "kp/login/claude");
    session
}

async fn started_free(client: &Client<TestContext>, repo: &TempRepo) -> Session {
    started(client, notes(repo)).await
}
