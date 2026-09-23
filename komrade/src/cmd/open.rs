use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::fmt::list::WriteList;
use clap::Args;
use komrade_machine::client::{OpenSessionAction, OpenSessionOpts};
use komrade_machine::prelude::*;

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
    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;

    let output = match client.open_session(&args.query, OpenSessionOpts::default()) {
        Ok(o) => o,
        Err(e) => match &*e {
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
            OpenSessionError::WindowsUnavailable => {
                bail!(CmdError::failed("No window manager available"));
            }
            OpenSessionError::PtyUnavailable => {
                bail!(CmdError::failed("No PTY backend available"));
            }
            OpenSessionError::CreateWindowFailed => {
                bail!(CmdError::failed("Failed to create window"));
            }
            OpenSessionError::SelectWindowFailed => {
                bail!(CmdError::failed("Failed to select window"));
            }
            OpenSessionError::AttachPtyFailed => {
                bail!(CmdError::failed("Failed to attach PTY to window"));
            }
            OpenSessionError::RespawnPtyFailed => {
                bail!(CmdError::failed("Failed to respawn PTY"));
            }
        },
    };

    let session = &output.session;
    match output.action {
        OpenSessionAction::OpenedWindow => {
            println!(
                "Switched to session {} ({})",
                session.short_id(),
                session.dir_name().unwrap_or("-")
            );
        }
        OpenSessionAction::CreatedWindow => {
            println!(
                "Opened session {} ({})",
                session.short_id(),
                session.dir_name().unwrap_or("-")
            );
        }
        OpenSessionAction::AttachedPty => {
            println!(
                "Attached to session {} ({})",
                session.short_id(),
                session.dir_name().unwrap_or("-")
            );
        }
    }

    Ok(())
}
