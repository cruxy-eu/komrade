use crate::cmd::session::named::{dir_name, short_id};
use crate::error::CmdError;
use crate::fmt::table::Table;
use crate::local_daemon::SocketArgs;
use crate::local_daemon::asking::as_proven;
use clap::Args;
use komrade_machine::prelude::*;
use komrade_sessions_client::{PruneSessions, Session, TerminalState};

/// Arguments for the prune command.
#[derive(Args)]
pub struct PruneArgs {
    /// Show what would be pruned without removing
    #[arg(long)]
    pub dry_run: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

pub async fn prune(args: PruneArgs) -> Result<(), CmdError> {
    let daemon = as_proven(args.daemon).await?;
    let mut stale = daemon.session_list().await?.sessions;
    stale.retain(|session| session.state == TerminalState::Gone);
    if stale.is_empty() {
        println!("No stale sessions found.");
        return Ok(());
    }
    if args.dry_run {
        print(&stale);
        println!(
            "\nWould prune {} session(s). Run without --dry-run to remove.",
            stale.len()
        );
        return Ok(());
    }

    let ids = stale.into_iter().map(|session| session.id).collect();
    let pruned = daemon
        .sessions()
        .prune_sessions(PruneSessions { ids })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match pruned {
        Ok(pruned) => {
            print(&pruned.sessions);
            println!("\nPruned {} session(s).", pruned.sessions.len());
            Ok(())
        }
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
}

fn print(sessions: &[Session]) {
    let mut table = Table::new().headers(vec!["ID", "DIR", "BRANCH"]);
    for session in sessions {
        table = table.row(vec![
            short_id(session).to_owned(),
            dir_name(session).to_owned(),
            session.branch.clone().unwrap_or_default(),
        ]);
    }
    table.print();
}
