//! `komrade-dev`: the daemon over seeded parts in memory, for working on komrade without a worktree, a forge or tmux.
//!
//! It touches nothing that komrade keeps, and forgets everything when it stops. A command reaches it with
//! `KOMRADE_SOCKET`, because its socket is its own, `komrade-dev.sock`.
//! Its HTTP address is by default the one of the real daemon, so next to one that runs it needs `--listen`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use komrade_daemon::{Control, CoreIssues, Nudge, ServeOpts};
use komrade_dirs::KomradeDirs;
use komrade_events::MemoryBus;
use komrade_journal::JournalConfig;
use komrade_questions::QuestionStores;
use komrade_review::ReviewStores;
use komrade_session::SessionStores;

mod archive;
mod dev;
mod fleet;
mod mail;
mod questions;
mod review;
mod sessions;
mod stamps;
mod terminal;
mod workspaces;

use archive::DevArchive;
use dev::{DevServer, seed_issues};
use fleet::DevFleet;
use mail::DevMail;
use review::DevReview;
use sessions::DevSessions;
use workspaces::DevWorkspaces;

#[derive(Debug, Parser)]
#[command(name = "komrade-dev")]
struct Args {
    /// Address for the HTTP API.
    #[clap(long, env = "KOMRADE_LISTEN", default_value = "127.0.0.1:5667")]
    listen: SocketAddr,

    /// Unix socket the CLI talks to [default: $XDG_RUNTIME_DIR/komrade/komrade-dev.sock]
    #[clap(long)]
    socket: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    komrade_logging::init();

    let args = Args::parse();

    // Dev data lives in an in-memory store, created fresh on every start.
    let store = komrade_store_sqlite::SqliteStore::open_at(":memory:").await?;
    // No reconcile loop runs in dev, so nudges go nowhere.
    let issues = CoreIssues::new(store, Nudge::new());
    seed_issues(&issues).await;
    let ops = Arc::new(DevServer::new(issues));

    let control = control().await?;

    // A separate socket from the real daemon's. Next to one that runs, `--listen` is needed too.
    let socket = match args.socket {
        Some(socket) => socket,
        None => KomradeDirs::from_env()?.socket("komrade-dev"),
    };
    let opts = ServeOpts {
        listen: args.listen,
        socket,
    };
    komrade_daemon::serve(ops, opts, control, || {}).await?;
    Ok(())
}

/// Every feature, over what is seeded for it.
async fn control() -> Result<Control, Box<dyn std::error::Error>> {
    let archive = DevArchive::with(fleet::directory(), workspaces::kept());
    let workspaces = DevWorkspaces::seeded(archive.clone());
    let outside = workspaces.outside();
    let bus = MemoryBus::default();
    let token_key = komrade_daemon::token_key(archive.token_key()).await;
    let mail = DevMail::seeded(archive.clone()).await;
    questions::seed_log(QuestionStores::questions(&archive)).await?;
    review::seed_stamps(ReviewStores::review_logs(&archive)).await?;
    let questions_in = archive.clone();
    let control = Control::default()
        .with_journal(archive.clone(), JournalConfig::default())
        .await?
        .with_review(DevReview::seeded(archive.clone()), bus.clone())
        .await?
        .with_fleet(DevFleet::seeded(archive), bus.clone())
        .await?
        .with_sessions(DevSessions::seeded(token_key))?
        .with_workspaces_and(workspaces, outside, bus.clone())
        .await?
        .with_walkie_talkie(mail, bus.clone())?
        .with_questions(questions_in, questions::config(), bus)
        .await?;
    if let Some(asked) = control.questions() {
        for ask in questions::seeds() {
            asked.take(ask)?;
        }
    }
    Ok(control)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use komrade_control_client::{ControlClient, ControlClientConfiguration};
    use komrade_sessions_client::{SessionsClient, Token};
    use komrade_walkie_talkie_client::{
        Check, MailText, Send, SendError, SendKind, Then, WalkieTalkieClient,
    };

    use super::*;

    /// The whole of a daemon: who shows a token is found by the sessions, and whom it writes to by the workspaces.
    #[tokio::test]
    async fn a_session_writes_to_another_one_and_to_me() {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("dev.sock");
        let store = komrade_store_sqlite::SqliteStore::open_at(":memory:")
            .await
            .unwrap();
        let ops = Arc::new(DevServer::new(CoreIssues::new(store, Nudge::new())));
        let opts = ServeOpts {
            listen: ([127, 0, 0, 1], 0).into(),
            socket: socket.clone(),
        };
        let control = control().await.unwrap();
        let (listens, listening) = tokio::sync::oneshot::channel();
        tokio::spawn(komrade_daemon::serve(ops, opts, control, || {
            let _ = listens.send(());
        }));
        listening.await.unwrap();
        let client = |token: Option<Token>| {
            let configuration = ControlClientConfiguration {
                token,
                ..ControlClientConfiguration::new(socket.clone())
            };
            ControlClient::new(configuration).unwrap()
        };
        let agent = async |id: &str| {
            let sessions = SessionsClient::new(client(None));
            let taken = sessions.take_session_token(id.into()).await.unwrap();
            WalkieTalkieClient::new(client(Some(taken.unwrap().token)))
        };
        let (main, auth) = (agent("b7c8d9e0").await, agent("c3d4e5f6").await);
        let me = WalkieTalkieClient::new(client(None));
        let note = |to: &str| Send {
            request: format!("note-to-{}", to.replace('@', "-")),
            to: to.to_owned(),
            kind: SendKind::Note,
            subject: MailText::new("Done"),
            body: MailText::default(),
            near: None,
            r#in: None,
        };
        let send = async |to: &str| {
            loop {
                match auth.send(&note(to)).await.unwrap() {
                    // The workspaces are read as the daemon starts.
                    Err(SendError::AddressesNotKnown { .. }) => {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    sent => return sent.unwrap(),
                }
            }
        };

        let done = tokio::time::timeout(Duration::from_secs(20), async {
            let to_main = send("claude@main").await;
            send("dev").await;
            let check = Check {
                request: "check-main".to_owned(),
                replies_to: None,
                then: Then::MarkRead,
                characters: 24_000,
            };
            let checked = main.check(&check).await.unwrap().unwrap();
            (to_main, checked, me.my_mail().await.unwrap())
        });
        let (to_main, checked, mine) = done.await.expect("the daemon answers in time");

        assert_eq!(to_main.to.to_string(), "claude@widgets/main");
        let last = checked.messages.last().unwrap();
        assert_eq!(last.id, to_main.id);
        assert_eq!(last.from.to_string(), "claude@widgets/auth");
        assert_eq!((mine.unread, mine.safehouses.len()), (3, 3));
    }
}
