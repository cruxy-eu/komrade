//! Tests for stopping the session the caller is in.

mod common;

use komrade_machine::SessionOnMachine;

use chrono::DateTime;
use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::client::{
    AtRisk, Caller, Lobby, StopSessionError, StopSessionOpts, WhenWorkWouldBeLost,
};
use komrade_pty::{PtyBackend, PtyName};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn in_session(session: &PtyName) -> Caller {
    Caller::InSession {
        terminal: komrade_session::TerminalName::new(session.as_str()),
        lobby: Lobby {
            command: "komrade session pick".to_string(),
            cwd: PathBuf::from("/home/me"),
        },
        now: DateTime::parse_from_rfc3339("2026-12-10T09:15:00+01:00").unwrap(),
    }
}

/// An asker that answers `answer` and keeps what it was asked.
fn asker(answer: bool) -> (WhenWorkWouldBeLost, Arc<Mutex<Vec<AtRisk>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    let ask = WhenWorkWouldBeLost::Ask(Box::new(move |_, at_risk| {
        kept.lock().unwrap().push(*at_risk);
        answer
    }));
    (ask, asked)
}

#[tokio::test]
async fn a_clean_session_stops_without_asking_and_sends_me_to_the_lobby() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("clean", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    let (ask, asked) = asker(false);

    let stopped = client
        .stop_session(StopSessionOpts {
            caller: in_session(&started.pty()),
            when_work_would_be_lost: ask,
        })
        .await
        .unwrap();

    assert_eq!(stopped.session.id, started.id);
    assert!(asked.lock().unwrap().is_empty());
    assert!(!started.path.exists());
    assert_eq!(
        client.pty().unwrap().sent_clients(),
        vec![(started.pty(), PtyName::new(Lobby::name().as_str()))]
    );
}

#[tokio::test]
async fn work_that_would_be_lost_is_asked_about_and_a_yes_stops_it() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("dirty yes", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    std::fs::write(started.path.join("work.txt"), "not committed").unwrap();
    let (ask, asked) = asker(true);

    client
        .stop_session(StopSessionOpts {
            caller: in_session(&started.pty()),
            when_work_would_be_lost: ask,
        })
        .await
        .unwrap();

    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].uncommitted_changes);
    assert!(!started.path.exists());
}

#[tokio::test]
async fn a_session_that_is_renamed_while_i_am_asked_ends_under_its_new_name() {
    let repo = TempRepo::new();
    let client = Arc::new(repo.client().build());
    let started = client
        .start_session("dirty renamed", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    std::fs::write(started.path.join("work.txt"), "not committed").unwrap();
    let elsewhere = Arc::clone(&client);
    let id = started.id.clone();
    let ask = WhenWorkWouldBeLost::Ask(Box::new(move |_, _| {
        // Another process renames it, while this one waits for the answer.
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            let name = komrade_session::SessionName::new("renamed").unwrap();
            runtime
                .block_on(elsewhere.rename_session(id, name))
                .unwrap();
        })
        .join()
        .unwrap();
        true
    }));

    client
        .stop_session(StopSessionOpts {
            caller: in_session(&started.pty()),
            when_work_would_be_lost: ask,
        })
        .await
        .unwrap();

    let pty = client.pty().unwrap();
    assert!(pty.connect(&PtyName::new("renamed")).is_err());
    assert_eq!(
        pty.sent_clients(),
        vec![(
            PtyName::new("renamed"),
            PtyName::new(Lobby::name().as_str())
        )]
    );
}

#[tokio::test]
async fn a_no_keeps_the_session_whole() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("dirty no", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    std::fs::write(started.path.join("work.txt"), "not committed").unwrap();
    let (ask, asked) = asker(false);
    let before = client.pty().unwrap().calls().len();

    let refused = client
        .stop_session(StopSessionOpts {
            caller: in_session(&started.pty()),
            when_work_would_be_lost: ask,
        })
        .await
        .unwrap_err();

    assert!(matches!(refused, StopSessionError::Cancelled));
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert!(started.path.exists());
    assert_eq!(client.pty().unwrap().calls().len(), before);
}

#[tokio::test]
async fn forcing_stops_without_asking() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("dirty forced", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    std::fs::write(started.path.join("work.txt"), "not committed").unwrap();

    client
        .stop_session(StopSessionOpts {
            caller: in_session(&started.pty()),
            when_work_would_be_lost: WhenWorkWouldBeLost::Force,
        })
        .await
        .unwrap();

    assert!(!started.path.exists());
}

#[tokio::test]
async fn a_tmux_session_that_is_none_of_komrade_s_is_refused() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("not this one", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    let (ask, asked) = asker(true);

    let refused = client
        .stop_session(StopSessionOpts {
            caller: in_session(&PtyName::new("notes")),
            when_work_would_be_lost: ask,
        })
        .await
        .unwrap_err();

    assert!(
        matches!(refused, StopSessionError::NotAKomradeSession { name } if name.as_str() == "notes")
    );
    assert!(asked.lock().unwrap().is_empty());
    assert!(started.path.exists());
}

#[tokio::test]
async fn outside_tmux_is_refused() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let refused = client
        .stop_session(StopSessionOpts {
            caller: Caller::Elsewhere,
            when_work_would_be_lost: WhenWorkWouldBeLost::Force,
        })
        .await
        .unwrap_err();

    assert!(matches!(refused, StopSessionError::OutsideAnySession));
}

/// A client as the CLI builds one to stop `session`: git opened at `git_at`,
/// with the registry and the tmux session that the session is in.
async fn client_with_git_at(
    repo: &TempRepo,
    session: &komrade_machine::prelude::Session,
    git_at: &std::path::Path,
) -> komrade_machine::Client<common::TestContext> {
    use komrade_machine::Context;
    use komrade_machine::prelude::SessionStore;
    use komrade_pty::PtyBackend;
    let client = repo.client().git_at(git_at).build();
    client.context().sessions().save(session).await.unwrap();
    client
        .pty()
        .unwrap()
        .spawn_shell(&session.pty(), &session.path)
        .unwrap();
    client
}

#[tokio::test]
async fn stopping_with_git_opened_at_the_session_s_worktree_removes_it_from_its_own_repository() {
    let repo = TempRepo::new();
    let started = repo
        .client()
        .build()
        .start_session("stopped from elsewhere", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    let client = client_with_git_at(&repo, &started, &started.path).await;

    client
        .stop_session(StopSessionOpts {
            caller: in_session(&started.pty()),
            when_work_would_be_lost: WhenWorkWouldBeLost::Force,
        })
        .await
        .unwrap();

    assert!(!started.path.exists());
    assert!(!repo.list_worktrees().contains(&started.path));
}

#[tokio::test]
async fn git_opened_in_another_repository_cannot_remove_the_session_s_worktree() {
    let repo = TempRepo::new();
    let started = repo
        .client()
        .build()
        .start_session(
            "stopped from another repository",
            StartSessionOpts::default(),
        )
        .await
        .unwrap()
        .session;
    let elsewhere = TempRepo::new();
    let client = client_with_git_at(&repo, &started, &elsewhere.path).await;

    let failed = client
        .stop_session(StopSessionOpts {
            caller: in_session(&started.pty()),
            when_work_would_be_lost: WhenWorkWouldBeLost::Force,
        })
        .await;

    assert!(failed.is_err());
    assert!(started.path.exists());
}

#[tokio::test]
async fn the_session_of_the_caller_is_found_before_any_git_is_opened() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("found first", StartSessionOpts::default())
        .await
        .unwrap()
        .session;

    let found = client
        .session_of(&in_session(&started.pty()))
        .await
        .unwrap();

    assert_eq!(found.id, started.id);
    assert_eq!(found.path, started.path);
}
