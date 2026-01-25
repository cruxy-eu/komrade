use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::cmd::CmdError;
use crate::fmt::table::Table;
use clap::Args;
use komrade_core::prelude::*;
use komrade_core::{PruneSessionsError, PruneSessionsOpts};
use komrade_tmux::Window;

/// Arguments for the prune command.
#[derive(Args)]
pub struct PruneArgs {
    /// Show what would be pruned without removing
    #[arg(long)]
    pub dry_run: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for PruneArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub fn prune(args: PruneArgs) -> Result<(), CmdError> {
    let client = args.client().or_raise(|| CmdError::failed("Failed to create client"))?;
    let opts = PruneSessionsOpts::default().dry_run(args.dry_run);
    let output = match client.prune_sessions(opts) {
        Ok(o) => o,
        Err(e) => match e.current_value() {
            PruneSessionsError::Cancelled => {
                println!("Aborted.");
                return Ok(());
            }
            err => bail!(CmdError::failed(err.to_string())),
        },
    };

    if output.sessions.is_empty() {
        println!("No stale sessions found.");
        return Ok(());
    }

    // Show table of stale sessions
    let mut table = Table::new().headers(vec!["ID", "DIR", "BRANCH"]);
    for session in &output.sessions {
        table = table.row(vec![
            session.short_id().to_string(),
            session.dir_name().unwrap_or("-").to_string(),
            session.branch.clone(),
        ]);
    }
    table.print();

    if output.dry_run {
        println!(
            "\nWould prune {} session(s). Run without --dry-run to remove.",
            output.sessions.len()
        );
    } else {
        // Kill tmux windows for pruned sessions
        for session in &output.sessions {
            if let Ok(Some(window)) = Window::find_by("@komrade_session", session.id.as_str()) {
                let _ = window.kill();
            }
        }

        println!("\nPruned {} session(s).", output.sessions.len());
    }

    Ok(())
}
