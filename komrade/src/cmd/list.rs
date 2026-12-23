use crate::cmd::CmdError;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::fmt::output::OutputFormat;
use crate::fmt::session::{Checks, Listed};
use clap::Args;
use komrade_machine::prelude::*;

/// Arguments for the list command.
#[derive(Args)]
pub struct ListArgs {
    /// Leave out whether each tmux session runs
    #[arg(long)]
    pub skip_checks: bool,

    /// Output format
    #[arg(short, long, value_enum, default_value = "table")]
    pub output: OutputFormat,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

pub async fn list(args: ListArgs) -> Result<(), CmdError> {
    let list = ControlPlane::at(args.daemon)?.session_list().await?;
    let checks = if args.skip_checks {
        Checks::Skipped
    } else {
        Checks::Shown
    };
    args.output
        .print(&Listed {
            sessions: list.sessions,
            checks,
        })
        .or_raise(|| CmdError::failed("Failed to print sessions"))
}
