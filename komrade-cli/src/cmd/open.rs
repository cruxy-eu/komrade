use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::cmd::CmdError;
use crate::fmt::list::WriteList;
use clap::Args;
use komrade_core::prelude::*;
use komrade_core::OpenSessionAction;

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

pub fn open(args: OpenArgs) -> Result<(), CmdError> {
    let client = args.client().or_raise(|| CmdError::failed("Failed to create client"))?;

    let output = match client.open_session(&args.query) {
        Ok(o) => o,
        Err(e) => match e.current_value() {
            OpenSessionError::Ambiguous(q, sessions) => {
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
            OpenSessionError::NotFound(q) => {
                bail!(CmdError::failed(format!("No session found matching '{q}'")));
            }
            OpenSessionError::Stale(session) => {
                bail!(CmdError::failed(format!(
                    "Session '{}' is stale (worktree no longer exists at {})",
                    session.short_id(),
                    session.path.display()
                )));
            }
            OpenSessionError::NotInsideTmux => {
                bail!(CmdError::failed("Not inside tmux"));
            }
            OpenSessionError::TmuxFailed(e) => {
                bail!(CmdError::failed(format!("Tmux error: {e}")));
            }
        },
    };

    let session = &output.session;
    match output.action {
        OpenSessionAction::Switched => {
            println!(
                "Switched to session {} ({})",
                session.short_id(),
                session.dir_name().unwrap_or("-")
            );
        }
        OpenSessionAction::Created => {
            println!(
                "Opened session {} ({})",
                session.short_id(),
                session.dir_name().unwrap_or("-")
            );
        }
    }

    Ok(())
}
