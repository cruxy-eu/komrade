//! Tests for PTY integration in start_session.

mod common;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::client::Context;
use komrade_machine::prelude::*;

#[tokio::test]
async fn start_spawns_a_pty_named_after_the_worktree() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("add user auth", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let pty = client.pty().unwrap();
    assert_eq!(
        pty.spawns(),
        vec![komrade_pty::PtyName::new(
            result.session.dir_name().unwrap()
        )]
    );
}

#[tokio::test]
async fn start_persists_the_pty_name_on_the_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("persist name test", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let stored = client
        .context()
        .sessions()
        .load()
        .await
        .unwrap()
        .into_iter()
        .find(|stored| stored.id.as_str() == result.session.id.as_str())
        .expect("Session not found in store");

    assert_eq!(
        stored.terminal,
        Some(komrade_session::TerminalName::for_directory(
            &result.session.path
        ))
    );
}

#[tokio::test]
async fn start_switches_only_when_asked() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    client
        .start_session("background session", StartSessionOpts::default())
        .await
        .expect("Failed to start session");
    assert!(client.context().seat().shown().is_empty());

    let result = client
        .start_session(
            "foreground session",
            StartSessionOpts::default().switch(true),
        )
        .await
        .expect("Failed to start session");
    let shown = client.context().seat().shown();
    assert_eq!(
        shown,
        [(result.session.terminal(), komrade_session::Show::LastUsed)]
    );
}
