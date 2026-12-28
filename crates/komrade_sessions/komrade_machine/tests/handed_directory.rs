//! Sessions that are started in a directory they are handed: named, renamed, and ended with the directory left alone.

mod common;

use common::{TempRepo, TestContext};
use komrade_machine::prelude::*;
use komrade_pty::{MockPtyCall, PtyName};
use komrade_session::{
    Place, SessionName, TerminalName, TerminalState, Terminals, WorkspaceAddress,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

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
        prompt: None,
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

#[tokio::test(start_paused = true)]
async fn a_line_is_typed_once_when_the_shell_reads_and_a_failure_ends_nothing() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let session = started(&client, notes(&repo)).await;
    let pty = client.pty().unwrap();
    let typed = || {
        let calls = pty.calls().into_iter();
        calls
            .filter(|call| matches!(call, MockPtyCall::TypeLine { .. }))
            .collect::<Vec<_>>()
    };

    pty.is_not_ready(3);
    let line = "npm run dev";
    let hold = || {
        client
            .hold_terminal(&session.terminal(), "it starts")
            .unwrap()
    };
    hold().type_line(line).await.unwrap();
    let once = MockPtyCall::TypeLine {
        name: session.pty(),
        line: line.to_owned(),
    };
    assert_eq!(typed(), std::slice::from_ref(&once));
    let name = session.pty();
    let out = MockPtyCall::KeepKeysOut {
        name: name.clone(),
        why: "it starts".to_owned(),
    };
    let calls = pty.calls();
    assert_eq!(calls[calls.len() - 2..], [out, once], "no key is before it");

    pty.is_not_ready(usize::MAX);
    let began = tokio::time::Instant::now();
    let never = hold().type_line(line).await;
    let waited = began.elapsed();
    let ten = std::time::Duration::from_secs(10);
    assert!(waited >= ten && waited < ten * 11 / 10, "{waited:?}");
    assert_eq!(pty.calls().last(), Some(&MockPtyCall::LetKeysIn { name }));
    let reason = never.unwrap_err().to_string();
    assert!(reason.contains("does not read"), "{reason}");
    assert_eq!(typed().len(), 1);
    let now = client.sessions_now().await.unwrap();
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
    client
        .end_session(ended.id, Caller::Elsewhere)
        .await
        .unwrap();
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

    client
        .end_session(started.id, Caller::Elsewhere)
        .await
        .unwrap();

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
        project: "kp".parse().unwrap(),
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
    let places = BTreeMap::from([(started.path.clone(), at_login())]);
    client.state_places(places).await.unwrap();
    started
}

#[tokio::test]
async fn every_kept_session_is_among_the_addresses_also_one_without() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let free = started(&client, notes(&repo)).await;
    let opts = StartInDirectoryOpts {
        directory: repo.worktrees_dir.clone(),
        place: at_login(),
        name: Some(name("claude")),
        prompt: None,
    };
    let at_an_address = started(&client, opts).await;

    let kept = client.addresses_kept().await.unwrap();

    let address = "claude@kp/login".parse().unwrap();
    assert_eq!(
        kept.of,
        BTreeMap::from([
            (free.id.clone(), None),
            (at_an_address.id.clone(), Some(address))
        ])
    );
    assert_eq!(kept.not_read, BTreeSet::new());

    let store = client.context().sessions();
    store.make_unreadable(at_an_address.id.clone());
    let kept = client.addresses_kept().await.unwrap();
    assert_eq!(kept.of, BTreeMap::from([(free.id, None)]));
    assert_eq!(kept.not_read, [at_an_address.id].into());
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
        .end_all_of(
            login(),
            BTreeMap::new(),
            vec![started.path.clone()],
            Caller::Elsewhere,
            |_| false,
            || true,
        )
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
async fn a_session_ends_with_the_workspace_whose_directory_it_is_in_now_and_with_no_other() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("fix login", StartSessionOpts::default())
        .await
        .unwrap()
        .session;

    let going = vec![started.path.clone()];
    let in_login = BTreeMap::from([(started.path.clone(), at_login())]);
    // Somebody else's checkout is there now, whatever was stated of it before.
    let of_others = BTreeMap::from([(started.path.clone(), Place::Free)]);

    let nowhere = client
        .end_all_of(
            login(),
            BTreeMap::new(),
            vec![],
            Caller::Elsewhere,
            |_| false,
            || true,
        )
        .await;
    let not_its_own = client
        .end_all_of(
            login(),
            of_others,
            vec![],
            Caller::Elsewhere,
            |_| false,
            || true,
        )
        .await;
    let ended = client
        .end_all_of(
            login(),
            in_login,
            going,
            Caller::Elsewhere,
            |_| false,
            || true,
        )
        .await
        .unwrap();

    assert!(nowhere.unwrap().is_empty());
    assert!(not_its_own.unwrap().is_empty());
    assert_eq!(ended.len(), 1);
}

#[tokio::test]
async fn no_further_session_ends_once_nobody_waits_for_it() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    for called in ["one", "two"] {
        let opts = StartInDirectoryOpts {
            place: at_login(),
            name: Some(name(called)),
            ..notes(&repo)
        };
        started(&client, opts).await;
    }
    let asked = AtomicUsize::new(0);
    let for_the_first = || asked.fetch_add(1, Ordering::Relaxed) == 0;

    let ended = client
        .end_all_of(
            login(),
            BTreeMap::new(),
            vec![],
            Caller::Elsewhere,
            |_| false,
            for_the_first,
        )
        .await;

    assert!(ended.is_err());
    let left = client.sessions_now().await.unwrap();
    let [left_alone] = left.records() else {
        panic!("one ended, and not both: {:?}", left.records());
    };
    assert_eq!(left.state_of(left_alone), TerminalState::Live);
}

#[tokio::test]
async fn a_session_whose_worktree_is_adopted_keeps_its_place_at_once() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("fix login", StartSessionOpts::default())
        .await
        .unwrap()
        .session;

    client.enroll(login(), &started.path).await.unwrap();
    // The CLI, with no daemon: it reads the record alone.
    let records = client.context().sessions().load().await.unwrap();

    assert_eq!(records[0].place, at_login());
    assert!(!records[0].takes_worktree_along());
}

#[tokio::test]
async fn what_was_stated_keeps_a_worktree_whose_session_says_nothing_of_it() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = adopted(&client).await;
    // The place was lost from the record, as when it could not be kept.
    let free = Session {
        place: Place::Free,
        ..started.clone()
    };
    client.context().sessions().save(&free).await.unwrap();

    client
        .remove_session(
            started.id.as_str(),
            RemoveSessionOpts::default().force(true),
        )
        .await
        .unwrap();

    assert!(started.path.is_dir());
    assert!(client.sessions_now().await.unwrap().records().is_empty());
}

#[tokio::test]
async fn a_terminal_that_is_not_alive_has_ended() {
    let backend = komrade_pty::MockPtyBackend::new();
    let terminals = komrade_machine::terminals::PtyTerminals::new(Some(&backend));

    let ended = Terminals::end(&terminals, &TerminalName::new("gone")).await;

    assert_eq!(ended, Ok(()));
}

fn at_login() -> Place {
    Place::Workspace { workspace: login() }
}

async fn started_in(client: &Client<TestContext>, host: &Session) -> Session {
    let opts = StartInDirectoryOpts {
        directory: host.path.clone(),
        place: Place::Free,
        name: Some(name("claude")),
        prompt: None,
    };
    let session = started(client, opts).await;
    assert_eq!(session.terminal().as_str(), "kp/login/claude");
    session
}

async fn started_free(client: &Client<TestContext>, repo: &TempRepo) -> Session {
    started(client, notes(repo)).await
}
