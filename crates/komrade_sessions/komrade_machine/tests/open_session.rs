//! Tests for opening/finding sessions.

mod common;

use komrade_agents::{AgentCli, ConversationId};
use komrade_session::{Conversation, Opened, Show};

use komrade_machine::SessionOnMachine;

use common::TempRepo;
use komrade_machine::StartSessionOpts;
use komrade_machine::client::{Context, OpenMode, OpenSessionOpts};
use komrade_machine::prelude::SessionStore;

#[tokio::test]
async fn open_by_id() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("feature to open", StartSessionOpts::default())
        .await
        .expect("Failed to start session");

    let session_id = start_result.session.id.clone();

    let open_result = client
        .open_session(session_id.as_str(), OpenSessionOpts::default())
        .await
        .expect("Failed to open session");

    assert_eq!(open_result.session().id, session_id);
    assert_eq!(open_result.session().prompt, "feature to open");
}

#[tokio::test]
async fn find_by_branch() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session(
            "find by branch test",
            StartSessionOpts::default().branch("findme/unique-branch"),
        )
        .await
        .expect("Failed to start session");

    let open_result = client
        .open_session("unique-branch", OpenSessionOpts::default())
        .await
        .expect("Failed to open session by branch");

    assert_eq!(open_result.session().id, start_result.session.id);
}

#[tokio::test]
async fn open_switches_to_the_running_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let session = client
        .start_session("switch test", StartSessionOpts::default())
        .await
        .expect("Failed to start session")
        .session;

    let open_result = client
        .open_session(session.id.as_str(), OpenSessionOpts::default())
        .await
        .expect("Failed to open session");

    let pty = client.pty().unwrap();
    assert!(matches!(open_result, Opened::Shown { .. }));
    let shown = client.context().seat().shown();
    assert_eq!(shown, [(session.terminal(), Show::LastUsed)]);
    assert_eq!(pty.spawns().len(), 1);
}

#[tokio::test]
async fn open_in_attach_mode_attaches() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let session = client
        .start_session("attach test", StartSessionOpts::default())
        .await
        .expect("Failed to start session")
        .session;

    let opts = OpenSessionOpts {
        mode: OpenMode::Attach,
        ..OpenSessionOpts::default()
    };
    client
        .open_session(session.id.as_str(), opts)
        .await
        .expect("Failed to open session");

    let shown = client.context().seat().shown();
    assert_eq!(shown, [(session.terminal(), Show::Here)]);
}

#[tokio::test]
async fn a_session_that_starts_again_still_knows_the_conversation_of_its_agent() {
    let repo = TempRepo::new();
    let client = repo.client().build();
    let session = client
        .start_session("conversation test", StartSessionOpts::default())
        .await
        .expect("Failed to start session")
        .session;
    let conversation = Conversation {
        cli: AgentCli::Claude,
        id: ConversationId::new("7c41e0b2").unwrap(),
    };

    client
        .keep_conversation(session.id.clone(), conversation.clone())
        .await
        .expect("the conversation is kept");
    client.pty().unwrap().mark_dead(&session.pty());
    let opened = client
        .open_session(session.id.as_str(), OpenSessionOpts::default())
        .await
        .expect("open should succeed by restarting");

    let Opened::Restarted { session } = opened else {
        panic!("its terminal ran: {opened:?}");
    };
    assert_eq!(session.conversation, Some(conversation));
}

#[tokio::test]
async fn open_restarts_a_session_that_is_gone() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let session = client
        .start_session("respawn test", StartSessionOpts::default())
        .await
        .expect("Failed to start session")
        .session;
    client.pty().unwrap().mark_dead(&session.pty());

    let open_result = client
        .open_session(session.id.as_str(), OpenSessionOpts::default())
        .await
        .expect("open should succeed by restarting");

    let pty = client.pty().unwrap();
    assert!(matches!(open_result, Opened::Restarted { .. }));
    assert_eq!(pty.spawns(), vec![session.pty(), session.pty()]);
    let shown = client.context().seat().shown();
    assert_eq!(shown, [(session.terminal(), Show::LastUsed)]);

    let stored = client
        .context()
        .sessions()
        .load()
        .await
        .unwrap()
        .into_iter()
        .find(|stored| stored.id.as_str() == session.id.as_str())
        .expect("Session should exist");
    assert_eq!(stored.terminal, Some(session.terminal()));
}

#[tokio::test]
async fn open_without_pty_returns_error() {
    let repo = TempRepo::new();
    let client = repo.client().without_pty().build();

    let session = komrade_machine::prelude::Session::builder()
        .id("nopty")
        .created_at(chrono::DateTime::UNIX_EPOCH)
        .path(repo.path.clone())
        .branch("main".to_string())
        .prompt("no pty")
        .build();
    client
        .context()
        .sessions()
        .save(&session)
        .await
        .expect("Failed to save session");

    let result = client
        .open_session(session.id.as_str(), OpenSessionOpts::default())
        .await;
    assert!(result.is_err());
}
