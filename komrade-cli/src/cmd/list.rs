use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::fmt::table::Table;
use clap::Args;
use komrade_check_git::DiffCheck;
use komrade_core::client::ListSessionsOpts;
use komrade_core::prelude::*;
use komrade_core::status::{CheckRegistry, StatusValue};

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

pub fn list(args: ListArgs) -> Result<(), CmdError> {
    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;
    let sessions = client
        .list_sessions(ListSessionsOpts::default())
        .or_raise(|| CmdError::failed("Failed to list sessions"))?;

    if sessions.is_empty() {
        println!("No sessions found");
        return Ok(());
    }

    // Build check registry if checks enabled
    let registry = if !args.skip_checks {
        if let Ok(git) = client.git() {
            let mut reg = CheckRegistry::new();
            reg.register(DiffCheck::new(git));
            Some(reg)
        } else {
            None
        }
    } else {
        None
    };

    let mut table = Table::new().headers(vec!["ID", "PATH", "BRANCH", "STATUS", "GIT", "PROMPT"]);
    for session in sessions {
        let status = if session.is_stale() { "stale" } else { "ok" };

        let git_col = if !session.is_stale() {
            if let Some(ref reg) = registry {
                let results = reg.run_all(&session);
                format_diff_stats(&results)
            } else {
                String::new()
            }
        } else {
            String::new()
        };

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

/// Extract diff stats from check results and format as "+N -N".
fn format_diff_stats(results: &[komrade_core::status::CheckResult]) -> String {
    for result in results {
        if let Some(StatusValue::DiffStats(diff)) = result.data.get("diff") {
            if diff.lines_added == 0 && diff.lines_removed == 0 {
                return String::new();
            }
            return format!(
                "\x1b[32m+{}\x1b[0m \x1b[31m-{}\x1b[0m",
                diff.lines_added, diff.lines_removed
            );
        }
    }
    String::new()
}
