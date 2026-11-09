use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::fmt::output::OutputFormat;
use clap::Args;
use komrade_machine::client::ListSessionsOpts;
use komrade_machine::prelude::*;

/// Arguments for the list command.
#[derive(Args)]
pub struct ListArgs {
    /// Skip running status checks
    #[arg(long)]
    pub skip_checks: bool,

    /// Output format
    #[arg(short, long, value_enum, default_value = "table")]
    pub output: OutputFormat,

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

    args.output
        .print(entries.as_slice())
        .or_raise(|| CmdError::failed("Failed to print sessions"))
}
