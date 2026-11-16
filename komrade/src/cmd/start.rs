//! `komrade start`: start work through the factory.
//!
//! Creates an enabled issue in the workflow's entry phase via the local
//! daemon; the workflow decides what happens next.

use std::path::PathBuf;

use clap::Args;
use komrade_api_client::StartIssueRequest;
use komrade_machine::prelude::*;

use crate::cmd::CmdError;
use crate::cmd::local_daemon::LocalDaemon;

/// Arguments for `komrade start`.
#[derive(Args)]
pub struct StartArgs {
    /// What to work on (becomes the issue title)
    #[arg(required = true, num_args = 1..)]
    pub title: Vec<String>,

    /// A longer description, used as the agent's brief
    #[arg(short, long, default_value = "")]
    pub description: String,

    /// The daemon's Unix socket [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,
}

pub async fn start(args: StartArgs) -> Result<(), CmdError> {
    let daemon = LocalDaemon::at(args.socket)?;
    let request = StartIssueRequest {
        title: args.title.join(" "),
        description: args.description,
    };
    let issue = daemon.answer(
        daemon.client.issues().start(&request).await,
        "Failed to start work",
    )?;

    println!(
        "Started #{} \"{}\" in {}",
        issue.number, issue.title, issue.phase
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fails_clearly_when_no_daemon_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let args = StartArgs {
            title: vec!["fix".into(), "the".into(), "login".into(), "bug".into()],
            description: String::new(),
            socket: Some(socket.clone()),
        };
        let err = start(args).await.unwrap_err();
        let CmdError::Failed(message) = &*err;
        assert!(
            message.starts_with(&format!(
                "No komrade daemon running (nothing listening on {})",
                socket.display()
            )),
            "{message}"
        );
    }
}
