use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::fmt::checks::{collect_check_columns, format_check_column};
use crate::fmt::table::Table;
use clap::Args;
use komrade_machine::client::ListSessionsOpts;
use komrade_machine::prelude::*;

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

    let check_columns = collect_check_columns(&entries);

    let mut headers = vec!["ID", "PATH", "BRANCH", "STATUS", "PROMPT"];
    let check_headers: Vec<String> = check_columns.iter().map(|id| id.to_uppercase()).collect();
    for h in &check_headers {
        headers.push(h);
    }

    let mut table = Table::new().headers(headers);
    for entry in &entries {
        let session = &entry.session;
        let status = if session.is_stale() { "stale" } else { "ok" };

        let mut row = vec![
            session.short_id().to_string(),
            session.short_path(),
            session.branch.clone(),
            status.to_string(),
            format!("\"{}\"", session.prompt),
        ];
        for col in &check_columns {
            row.push(format_check_column(&entry.checks, col));
        }

        table = table.row(row);
    }
    table.print();

    Ok(())
}
