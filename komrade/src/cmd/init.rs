use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, current_repo};
use clap::Args;
use komrade_machine::prelude::*;
use komrade_machine::{InitOpts, init_config};

/// Arguments for the init command.
#[derive(Args)]
pub struct InitArgs {
    /// Overwrite existing config file
    #[arg(short, long)]
    pub force: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for InitArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub fn init(args: InitArgs) -> Result<(), CmdError> {
    let _ = &args.global; // Available for future use
    let output = init_config(current_repo().config_file(), InitOpts { force: args.force })
        .or_raise(|| CmdError::failed("Failed to init config"))?;

    if output.created {
        println!("Created {}", output.path.display());
    } else {
        println!("Config file already exists: {}", output.path.display());
        println!("Use --force to overwrite");
    }

    Ok(())
}
