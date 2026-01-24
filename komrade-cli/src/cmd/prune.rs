use crate::Error;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::table::Table;
use clap::Args;
use komrade_core::PruneSessionsOpts;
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

pub fn prune(args: PruneArgs) -> Result<(), Error> {
    let client = args.client()?;

    let opts = PruneSessionsOpts::default().dry_run(args.dry_run);

    let output = client
        .prune_sessions(opts)
        .map_err(|e| Error::RunCommand(format!("prune: {}", e.current_value())))?;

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
