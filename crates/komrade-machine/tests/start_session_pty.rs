//! Tests for PTY integration in start_session.

mod common;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::client::Context;
use komrade_machine::prelude::*;
use komrade_pty::{MockPtyCall, PtyColor, SpawnOpts};

#[test]
fn start_spawns_a_pty_named_after_the_worktree() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("add user auth", StartSessionOpts::default())
        .expect("Failed to start session");

    let pty = client.pty().unwrap();
    assert_eq!(pty.spawns(), vec![result.session.default_pty_name()]);
}

#[test]
fn start_persists_the_pty_name_on_the_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("persist name test", StartSessionOpts::default())
        .expect("Failed to start session");

    let stored = client
        .context()
        .sessions()
        .get(result.session.id.as_str())
        .unwrap()
        .expect("Session not found in store");

    assert_eq!(stored.pty_name, Some(result.session.default_pty_name()));
}

#[test]
fn start_switches_only_when_asked() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    client
        .start_session("background session", StartSessionOpts::default())
        .expect("Failed to start session");
    assert!(client.pty().unwrap().switches().is_empty());

    let result = client
        .start_session(
            "foreground session",
            StartSessionOpts::default().switch(true),
        )
        .expect("Failed to start session");
    assert_eq!(
        client.pty().unwrap().switches(),
        vec![result.session.pty_name()]
    );
}

#[test]
fn start_in_a_coloured_project_spawns_the_session_in_its_colour() {
    let repo = TempRepo::new();
    let client = repo.client().project_color("teal").build();

    let result = client
        .start_session("coloured session", StartSessionOpts::default())
        .expect("Failed to start session");

    assert!(
        client
            .pty()
            .unwrap()
            .calls()
            .contains(&MockPtyCall::SpawnShell {
                name: result.session.default_pty_name(),
                cwd: result.session.path.clone(),
                opts: SpawnOpts::default().color("teal".parse::<PtyColor>().unwrap()),
            })
    );
}
