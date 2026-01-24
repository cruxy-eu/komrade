use crate::Error;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::table::Table;
use clap::Args;
use komrade_core::ListOpts;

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

pub fn list(args: ListArgs) -> Result<(), Error> {
    let client = args.client()?;
    let sessions = client
        .list_sessions(ListOpts::new().include_stale(true))
        .map_err(|e| Error::RunCommand(format!("{:?}", e)))?;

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
