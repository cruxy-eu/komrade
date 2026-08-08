use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use clap::Args;
use komrade_core::client::CdSessionOpts;
use komrade_core::prelude::*;

/// Arguments for the cd command.
#[derive(Args)]
pub struct CdArgs {
    /// Session query (id, directory name, branch, or prompt words)
    #[arg(required = true, num_args = 1..)]
    pub query: Vec<String>,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for CdArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub fn cd(args: CdArgs) -> Result<(), CmdError> {
    let query = args.query.join(" ");

    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;

    let output = match client.cd_session(&query, CdSessionOpts::default()) {
        Ok(o) => o,
        Err(e) => match &*e {
            CdSessionError::NotFound(q) => {
                bail!(CmdError::failed(format!("No session found matching '{q}'")));
            }
            CdSessionError::Stale(session) => {
                bail!(CmdError::failed(format!(
                    "Session '{}' is stale (worktree no longer exists at {})",
                    session.short_id(),
                    session.path.display()
                )));
            }
        },
    };

    // Print the target directory so a shell wrapper can `cd` into it:
    //   cd "$(komrade cd "$@")"
    println!("{}", output.session.path.display());

    Ok(())
}
