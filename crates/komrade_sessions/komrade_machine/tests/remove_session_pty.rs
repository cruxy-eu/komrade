//! Tests for PTY integration in remove_session.

mod common;

use chrono::{DateTime, FixedOffset};
use common::TempRepo;
use komrade_machine::client::{Caller, Lobby, RemoveSessionOpts};
use komrade_machine::prelude::*;
use komrade_machine::{Client, RemoveSessionError, StartSessionOpts};
use komrade_pty::{MockPtyBackend, MockPtyCall, PtyBackend, PtyName};
use komrade_session::{Bulletin, EndSessionError, MemorySeat, SeatCall, TerminalName};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn lobby() -> Lobby {
    Lobby {
        command: "komrade session pick".to_string(),
        cwd: PathBuf::from("/home/me"),
    }
}

fn now() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-12-10T09:15:00+01:00").unwrap()
}

fn in_session(session: &PtyName) -> Caller {
    Caller::InSession {
        terminal: TerminalName::new(session.as_str()),
        lobby: lobby(),
        now: now(),
    }
}

fn lobby_name() -> PtyName {
    PtyName::new(Lobby::name().as_str())
}

fn terminal(name: &PtyName) -> TerminalName {
    TerminalName::new(name.as_str())
}

/// The calls made from removing on, leaving out those of starting.
fn calls_since_start(client: &Client<common::TestContext>, started: usize) -> Vec<MockPtyCall> {
    client.pty().unwrap().calls().split_off(started)
}

#[tokio::test]
async fn rm_connects_to_pty_for_kill() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("test pty rm", StartSessionOpts::default())
        .await
        .unwrap();

    let expected = start_result.session.pty();

    client
        .remove_session(
            start_result.session.short_id(),
            RemoveSessionOpts::default().force(true),
        )
        .await
        .unwrap();

    client.pty().unwrap().assert_connected(&expected);
}

#[tokio::test]
async fn a_session_whose_terminal_does_not_end_is_not_said_to_be_removed_and_is_removed_later() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("lives on", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    let pty = client.pty().unwrap();
    pty.fail_to_kill(&started.pty());
    let force = || RemoveSessionOpts::default().force(true);

    let refused = client.remove_session(started.short_id(), force()).await;
    pty.mark_dead(&started.pty());
    let removed = client.remove_session(started.short_id(), force()).await;

    assert!(matches!(
        refused,
        Err(RemoveSessionError::Refused {
            error: EndSessionError::TerminalLeft { .. }
        })
    ));
    assert_eq!(removed.unwrap().session.id, started.id);
}

#[tokio::test]
async fn a_worktree_stays_while_the_terminals_cannot_be_listed() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("may run", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    client.pty().unwrap().fail_to_list("no answer");

    let refused = client
        .remove_session(started.short_id(), RemoveSessionOpts::default().force(true))
        .await;

    assert!(started.path.exists(), "{refused:?}");
    assert!(
        matches!(&refused, Err(RemoveSessionError::TerminalsNotListed { reason }) if reason.contains("no answer")),
        "{refused:?}"
    );
}

#[tokio::test]
async fn the_session_is_killed_once_its_worktree_is_gone() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("killed last", StartSessionOpts::default())
        .await
        .unwrap()
        .session;

    client
        .remove_session(started.short_id(), RemoveSessionOpts::default().force(true))
        .await
        .unwrap();

    assert!(!started.path.exists());
    assert!(client.context().sessions().load().await.unwrap().is_empty());
    assert_eq!(
        client.pty().unwrap().calls().last(),
        Some(&MockPtyCall::Kill {
            name: started.pty()
        })
    );
}

#[tokio::test]
async fn a_removal_that_is_refused_ends_no_session_and_sends_nobody_away() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("refused", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    std::fs::write(started.path.join("work.txt"), "not committed").unwrap();
    let before = client.pty().unwrap().calls().len();

    let refused = client
        .remove_session(
            started.short_id(),
            RemoveSessionOpts::default().caller(in_session(&started.pty())),
        )
        .await
        .unwrap_err();

    assert!(matches!(refused, RemoveSessionError::UncommittedChanges));
    assert!(started.path.exists());
    assert_eq!(calls_since_start(&client, before), vec![]);
}

#[tokio::test]
async fn removing_the_session_i_am_in_sends_me_to_a_new_lobby_before_it_ends() {
    let repo = TempRepo::new();
    let pty = MockPtyBackend::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seat = MemorySeat::outside().telling({
        let (pty, asked) = (pty.clone(), Arc::clone(&asked));
        move |call| {
            let done_before = pty.calls().len();
            asked.lock().unwrap().push((done_before, call.clone()));
        }
    });
    let client = repo.client().pty(pty).seat(seat).build();
    let started = client
        .start_session("the one i am in", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    let mine = started.pty();
    let before = client.pty().unwrap().calls().len();

    client
        .remove_session(
            started.short_id(),
            RemoveSessionOpts::default()
                .force(true)
                .caller(in_session(&mine)),
        )
        .await
        .unwrap();

    assert_eq!(
        calls_since_start(&client, before),
        vec![
            MockPtyCall::Spawn {
                cmd: "komrade session pick".to_string(),
                name: lobby_name(),
                cwd: PathBuf::from("/home/me"),
            },
            MockPtyCall::Connect { name: mine.clone() },
            MockPtyCall::Kill { name: mine.clone() },
        ]
    );
    // Both come once the lobby runs, and before the terminal is looked for to end it.
    let once_the_lobby_runs = before + 1;
    let bulletin = Bulletin::of_removal(&terminal(&mine), now(), 0);
    assert_eq!(
        *asked.lock().unwrap(),
        [
            (
                once_the_lobby_runs,
                SeatCall::Announce(Lobby::name(), bulletin.lines)
            ),
            (
                once_the_lobby_runs,
                SeatCall::MoveAll {
                    from: terminal(&mine),
                    to: Lobby::name(),
                }
            ),
        ]
    );
}

#[tokio::test]
async fn a_lobby_that_is_there_is_used_as_it_is() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("lobby is there", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    let mine = started.pty();
    let pty = client.pty().unwrap();
    pty.spawn(
        "komrade session pick",
        &lobby_name(),
        &PathBuf::from("/home/me"),
    )
    .unwrap();

    client
        .remove_session(
            started.short_id(),
            RemoveSessionOpts::default()
                .force(true)
                .caller(in_session(&mine)),
        )
        .await
        .unwrap();

    assert_eq!(pty.spawns().last(), Some(&lobby_name()));
    assert_eq!(
        pty.spawns().iter().filter(|n| **n == lobby_name()).count(),
        1
    );
    let moved = client.context().seat().moved();
    assert_eq!(moved, [(terminal(&mine), Lobby::name())]);
}

#[tokio::test]
async fn removing_a_session_from_another_sends_nobody_away() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("not the one i am in", StartSessionOpts::default())
        .await
        .unwrap()
        .session;

    client
        .remove_session(
            started.short_id(),
            RemoveSessionOpts::default()
                .force(true)
                .caller(in_session(&PtyName::new("gmq/main"))),
        )
        .await
        .unwrap();

    let pty = client.pty().unwrap();
    assert!(client.context().seat().calls().is_empty());
    assert!(!pty.spawns().contains(&lobby_name()));
    assert_eq!(
        pty.calls().last(),
        Some(&MockPtyCall::Kill {
            name: started.pty()
        })
    );
}

#[tokio::test]
async fn removing_a_session_from_outside_any_sends_nobody_away() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("outside tmux", StartSessionOpts::default())
        .await
        .unwrap()
        .session;

    client
        .remove_session(started.short_id(), RemoveSessionOpts::default().force(true))
        .await
        .unwrap();

    let pty = client.pty().unwrap();
    assert!(client.context().seat().calls().is_empty());
    assert!(!pty.spawns().contains(&lobby_name()));
}

#[tokio::test]
async fn the_lobby_counts_the_sessions_still_standing_that_were_started_that_day() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("counted", StartSessionOpts::default())
        .await
        .unwrap()
        .session;
    let mine = started.pty();
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    for (id, dir, created_at) in [
        ("today", &dirs[0], "2026-12-10T00:30:00+01:00"),
        ("yesterday", &dirs[1], "2026-12-09T23:30:00+01:00"),
    ] {
        let session = Session::builder()
            .id(id)
            .path(dir.path())
            .branch("some/branch")
            .created_at(DateTime::parse_from_rfc3339(created_at).unwrap().to_utc())
            .build();
        client.context().sessions().save(&session).await.unwrap();
    }

    client
        .remove_session(
            started.short_id(),
            RemoveSessionOpts::default()
                .force(true)
                .caller(in_session(&mine)),
        )
        .await
        .unwrap();

    let calls = client.context().seat().calls();
    let announced = calls.into_iter().find_map(|call| match call {
        SeatCall::Announce(_, lines) => Some(lines),
        _ => None,
    });
    assert_eq!(
        announced,
        Some(Bulletin::of_removal(&terminal(&mine), now(), 1).lines)
    );
}
