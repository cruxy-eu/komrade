//! Tests for PTY integration in remove_session.

mod common;

use chrono::{DateTime, FixedOffset};
use common::TempRepo;
use komrade_machine::client::{Caller, Lobby, RemoveSessionOpts};
use komrade_machine::lobby::Bulletin;
use komrade_machine::prelude::*;
use komrade_machine::{Client, RemoveSessionError, StartSessionOpts};
use komrade_pty::{MockPtyCall, PtyBackend, PtyName};
use std::path::PathBuf;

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
        session: session.clone(),
        lobby: lobby(),
        now: now(),
    }
}

/// The calls made from removing on, leaving out those of starting.
fn calls_since_start(client: &Client<common::TestContext>, started: usize) -> Vec<MockPtyCall> {
    client.pty().unwrap().calls().split_off(started)
}

#[test]
fn rm_connects_to_pty_for_kill() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("test pty rm", StartSessionOpts::default())
        .unwrap();

    let expected = start_result.session.pty_name();

    client
        .remove_session(
            start_result.session.short_id(),
            RemoveSessionOpts::default().force(true),
        )
        .unwrap();

    client.pty().unwrap().assert_connected(&expected);
}

#[test]
fn the_session_is_killed_last_once_its_worktree_and_entry_are_gone() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("killed last", StartSessionOpts::default())
        .unwrap()
        .session;

    client
        .remove_session(started.short_id(), RemoveSessionOpts::default().force(true))
        .unwrap();

    assert!(!started.path.exists());
    assert!(
        client
            .context()
            .sessions()
            .list(ListOpts::new())
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        client.pty().unwrap().calls().last(),
        Some(&MockPtyCall::Kill {
            name: started.pty_name()
        })
    );
}

#[test]
fn a_removal_that_is_refused_ends_no_session_and_sends_nobody_away() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("refused", StartSessionOpts::default())
        .unwrap()
        .session;
    std::fs::write(started.path.join("work.txt"), "not committed").unwrap();
    let before = client.pty().unwrap().calls().len();

    let refused = client
        .remove_session(
            started.short_id(),
            RemoveSessionOpts::default().caller(in_session(&started.pty_name())),
        )
        .unwrap_err();

    assert!(matches!(&*refused, RemoveSessionError::UncommittedChanges));
    assert!(started.path.exists());
    assert_eq!(calls_since_start(&client, before), vec![]);
}

#[test]
fn removing_the_session_i_am_in_sends_me_to_a_new_lobby_before_it_ends() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("the one i am in", StartSessionOpts::default())
        .unwrap()
        .session;
    let mine = started.pty_name();
    let before = client.pty().unwrap().calls().len();

    client
        .remove_session(
            started.short_id(),
            RemoveSessionOpts::default()
                .force(true)
                .caller(in_session(&mine)),
        )
        .unwrap();

    assert_eq!(
        calls_since_start(&client, before),
        vec![
            MockPtyCall::Connect { name: mine.clone() },
            MockPtyCall::Connect {
                name: Lobby::name()
            },
            MockPtyCall::Spawn {
                cmd: "komrade session pick".to_string(),
                name: Lobby::name(),
                cwd: PathBuf::from("/home/me"),
            },
            MockPtyCall::Announce {
                name: Lobby::name(),
                lines: Bulletin::of_removal(&mine, now(), 0).lines,
            },
            MockPtyCall::SendClientsTo {
                name: mine.clone(),
                to: Lobby::name(),
            },
            MockPtyCall::Kill { name: mine },
        ]
    );
}

#[test]
fn a_lobby_that_is_there_is_used_as_it_is() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("lobby is there", StartSessionOpts::default())
        .unwrap()
        .session;
    let mine = started.pty_name();
    let pty = client.pty().unwrap();
    pty.spawn(
        "komrade session pick",
        &Lobby::name(),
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
        .unwrap();

    assert_eq!(pty.spawns().last(), Some(&Lobby::name()));
    assert_eq!(
        pty.spawns().iter().filter(|n| **n == Lobby::name()).count(),
        1
    );
    assert_eq!(pty.sent_clients(), vec![(mine, Lobby::name())]);
}

#[test]
fn removing_a_session_from_another_sends_nobody_away() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("not the one i am in", StartSessionOpts::default())
        .unwrap()
        .session;

    client
        .remove_session(
            started.short_id(),
            RemoveSessionOpts::default()
                .force(true)
                .caller(in_session(&PtyName::new("gmq/main"))),
        )
        .unwrap();

    let pty = client.pty().unwrap();
    assert!(pty.sent_clients().is_empty());
    assert!(!pty.spawns().contains(&Lobby::name()));
    assert_eq!(
        pty.calls().last(),
        Some(&MockPtyCall::Kill {
            name: started.pty_name()
        })
    );
}

#[test]
fn removing_a_session_from_outside_any_sends_nobody_away() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("outside tmux", StartSessionOpts::default())
        .unwrap()
        .session;

    client
        .remove_session(started.short_id(), RemoveSessionOpts::default().force(true))
        .unwrap();

    let pty = client.pty().unwrap();
    assert!(pty.sent_clients().is_empty());
    assert!(!pty.spawns().contains(&Lobby::name()));
}

#[test]
fn the_lobby_counts_the_sessions_still_standing_that_were_started_that_day() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let started = client
        .start_session("counted", StartSessionOpts::default())
        .unwrap()
        .session;
    let mine = started.pty_name();
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let saved = |path: &std::path::Path, created_at: &str| {
        let session = Session::builder()
            .path(path)
            .branch("some/branch")
            .created_at(DateTime::parse_from_rfc3339(created_at).unwrap().to_utc())
            .build();
        client.context().sessions().save(&session).unwrap();
    };
    saved(dirs[0].path(), "2026-12-10T00:30:00+01:00");
    saved(dirs[1].path(), "2026-12-09T23:30:00+01:00");

    client
        .remove_session(
            started.short_id(),
            RemoveSessionOpts::default()
                .force(true)
                .caller(in_session(&mine)),
        )
        .unwrap();

    let announced = client
        .pty()
        .unwrap()
        .calls()
        .into_iter()
        .find_map(|call| match call {
            MockPtyCall::Announce { lines, .. } => Some(lines),
            _ => None,
        });
    assert_eq!(announced, Some(Bulletin::of_removal(&mine, now(), 1).lines));
}
