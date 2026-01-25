use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::fmt::list::WriteList;
use crate::prompt;
use clap::Args;
use komrade_core::prelude::*;
use komrade_tmux::Window;

/// Arguments for the rm command.
#[derive(Args)]
pub struct RmArgs {
    /// Session query (id, directory name, branch, or prompt words)
    #[arg(required = true, num_args = 1..)]
    pub query: Vec<String>,

    /// Skip confirmation prompt
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Force removal even with uncommitted or unpushed changes
    #[arg(short, long)]
    pub force: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for RmArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub fn rm(args: RmArgs) -> Result<(), CmdError> {
    let query = args.query.join(" ");

    let opts = RemoveSessionOpts::default().force(args.force);
    let opts = if args.yes {
        opts
    } else {
        opts.confirm(|session| {
            let message = format!(
                "Remove session {} ({})?\n  Branch: {}\n  Path: {}",
                session.short_id(),
                session.dir_name().unwrap_or("-"),
                session.branch,
                session.path.display()
            );
            prompt::confirm(&message)
        })
    };

    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;

    let output = match client.remove_session(&query, opts) {
        Ok(o) => o,
        Err(e) => match e.current_value() {
            RemoveSessionError::Cancelled => {
                println!("Aborted.");
                return Ok(());
            }
            RemoveSessionError::NotFound(q) => {
                bail!(CmdError::failed(format!("No session found matching '{q}'")));
            }
            RemoveSessionError::Ambiguous(q, sessions) => {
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
            RemoveSessionError::UncommittedChanges => {
                bail!(CmdError::failed(
                    "Uncommitted changes found. Please commit or stash them before removing the session."
                ));
            }
            RemoveSessionError::UnpushedCommits => {
                bail!(CmdError::failed(
                    "Unpushed commits found. Please push or stash them before removing the session."
                ));
            }
            _ => return Err(e.raise(CmdError::failed("Failed to remove session"))),
        },
    };

    // Kill tmux window if it exists
    // TODO: Move to core Client
    if let Ok(Some(window)) = Window::find_by("@komrade_session", output.session.id.as_str()) {
        let _ = window.kill();
    }

    println!(
        "Removed session {} ({})",
        output.session.short_id(),
        output.session.dir_name().unwrap_or("-")
    );

    Ok(())
}
