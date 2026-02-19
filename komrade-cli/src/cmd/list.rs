use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::fmt::checks::format_diff_stats;
use crate::fmt::table::Table;
use clap::Args;
use komrade_core::client::ListSessionsOpts;
use komrade_core::prelude::*;

/// Arguments for the list command.
#[derive(Args)]
pub struct ListArgs {
    /// Skip running status checks
    #[arg(long)]
    pub skip_checks: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for ListArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub async fn list(args: ListArgs) -> Result<(), CmdError> {
    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;

    let opts = ListSessionsOpts {
        skip_checks: args.skip_checks,
        ..ListSessionsOpts::default()
    };
    let entries = client
        .list_sessions(opts)
        .await
        .or_raise(|| CmdError::failed("Failed to list sessions"))?;

    if entries.is_empty() {
        println!("No sessions found");
        return Ok(());
    }

    let mut table = Table::new().headers(vec!["ID", "PATH", "BRANCH", "STATUS", "GIT", "PROMPT"]);
    for entry in entries {
        let session = &entry.session;
        let status = if session.is_stale() { "stale" } else { "ok" };
        let git_col = format_diff_stats(&entry.checks);

        table = table.row(vec![
            session.short_id().to_string(),
            session.short_path(),
            session.branch.clone(),
            status.to_string(),
            git_col,
            format!("\"{}\"", session.prompt),
        ]);
    }
    table.print();

    Ok(())
}
