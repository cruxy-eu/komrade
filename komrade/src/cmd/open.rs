use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::fmt::list::WriteList;
use clap::Args;
use komrade_machine::client::{OpenMode, OpenSessionOpts};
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

    let output = match client.open_session(&args.query, opts) {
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
            OpenSessionError::PtyUnavailable => {
                bail!(CmdError::failed("No PTY backend available"));
            }
            OpenSessionError::RespawnPtyFailed => {
                bail!(CmdError::failed("Failed to restart the session"));
            }
            OpenSessionError::SwitchFailed => {
                bail!(CmdError::failed("Failed to switch to the session"));
            }
            OpenSessionError::AttachFailed => {
                bail!(CmdError::failed("Failed to attach to the session"));
            }
        },
    };

    if output.restarted {
        let session = &output.session;
        println!(
            "Restarted session {} ({})",
            session.short_id(),
            session.pty_name()
        );
    }

    Ok(())
}
