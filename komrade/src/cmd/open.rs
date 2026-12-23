use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::fmt::list::WriteList;
use clap::Args;
use komrade_machine::client::{OpenMode, OpenSessionOpts};
use komrade_machine::prelude::*;
use komrade_session::{FindSessionError, OpenSessionError as Refusal, Opened, Show};

/// Arguments for the open command.
#[derive(Args)]
pub struct OpenArgs {
    /// Session query (id, directory name, branch, or prompt word)
    pub query: String,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for OpenArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub async fn open(args: OpenArgs) -> Result<(), CmdError> {
    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;

    // Inside tmux, switch this client to the session; outside, attach to it.
    let mode = if std::env::var_os("TMUX").is_some() {
        OpenMode::Switch
    } else {
        OpenMode::Attach
    };
    let opts = OpenSessionOpts {
        mode,
        ..OpenSessionOpts::default()
    };

    let output = match client.open_session(&args.query, opts).await {
        Ok(o) => o,
        Err(OpenSessionError::NotLoaded { reason }) => {
            bail!(CmdError::failed(format!(
                "Failed to read the sessions: {reason}"
            )));
        }
        Err(OpenSessionError::Refused { error }) => match error {
            Refusal::Unmatched {
                error: FindSessionError::Ambiguous { query: q, sessions },
            } => {
                if sessions.len() > 5 {
                    bail!(CmdError::failed(format!(
                        "Too many sessions match '{q}'. Be more specific."
                    )));
                }
                let mut buf = Vec::new();
                let _ = sessions.write_list(&mut buf);
                let list = String::from_utf8_lossy(&buf);
                bail!(CmdError::failed(format!(
                    "Multiple sessions match '{q}'. Be more specific:\n{list}"
                )));
            }
            Refusal::Unmatched {
                error: FindSessionError::NotFound { query: q },
            } => {
                bail!(CmdError::failed(format!("No session found matching '{q}'")));
            }
            Refusal::Gone { id, path } => {
                bail!(CmdError::failed(format!(
                    "Session '{}' is stale (worktree no longer exists at {})",
                    &id.as_str()[..8.min(id.as_str().len())],
                    path.display()
                )));
            }
            Refusal::Unreachable { id, reason, .. } => {
                bail!(CmdError::failed(format!(
                    "The directory of session '{}' cannot be reached: {reason}",
                    &id.as_str()[..8.min(id.as_str().len())]
                )));
            }
            Refusal::NotRestarted { .. } => {
                bail!(CmdError::failed("Failed to restart the session"));
            }
            Refusal::RestartedNotKept { reason, .. } => {
                bail!(CmdError::failed(format!(
                    "The session's tmux session was started again and runs, but the session could not be kept: {reason}"
                )));
            }
            Refusal::TerminalsNotListed { reason, .. } => {
                bail!(CmdError::failed(format!(
                    "Failed to tell whether the session runs: {reason}"
                )));
            }
            Refusal::NotShown {
                how: Show::Switch | Show::SwitchClient { .. },
                ..
            } => {
                bail!(CmdError::failed("Failed to switch to the session"));
            }
            Refusal::NotShown {
                how: Show::Attach, ..
            } => {
                bail!(CmdError::failed("Failed to attach to the session"));
            }
        },
        Err(error @ OpenSessionError::NotAnswered { .. }) => {
            bail!(CmdError::failed(error.to_string()));
        }
    };

    if let Opened::Restarted { session } = &output {
        println!(
            "Restarted session {} ({})",
            session.short_id(),
            session.terminal()
        );
    }

    Ok(())
}
