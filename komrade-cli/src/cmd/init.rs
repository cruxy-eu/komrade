use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs};
use clap::Args;
use komrade_core::prelude::*;
use komrade_core::{InitOpts, init_config};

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
    let result = match init_config(".komrade.toml", InitOpts { force: args.force }) {
        Ok(r) => r,
        Err(e) => bail!(CmdError::failed(e.to_string())),
    };

    if result.created {
        println!("Created {}", result.path.display());
    } else {
        println!("Config file already exists: {}", result.path.display());
        println!("Use --force to overwrite");
    }

    Ok(())
}
