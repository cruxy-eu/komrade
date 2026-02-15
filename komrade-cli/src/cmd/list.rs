use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::fmt::table::Table;
use clap::Args;
use komrade_core::client::ListSessionsOpts;
use komrade_core::prelude::*;

/// Arguments for the list command.
#[derive(Args)]
pub struct ListArgs {
    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for ListArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub fn list(args: ListArgs) -> Result<(), CmdError> {
    let client = args.client().or_raise(|| CmdError::failed("Failed to create client"))?;
    let sessions = client
        .list_sessions(ListSessionsOpts::default())
        .or_raise(|| CmdError::failed("Failed to list sessions"))?;

    if sessions.is_empty() {
        println!("No sessions found");
        return Ok(());
    }

    let mut table = Table::new().headers(vec!["ID", "PATH", "BRANCH", "STATUS", "PROMPT"]);
    for session in sessions {
        let status = if session.is_stale() { "stale" } else { "ok" };
        table = table.row(vec![
            session.short_id().to_string(),
            session.short_path(),
            session.branch.clone(),
            status.to_string(),
            format!("\"{}\"", session.prompt),
        ]);
    }
    table.print();

    Ok(())
}
