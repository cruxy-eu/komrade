use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient, current_repo};
use clap::Args;
use komrade_dirs::KomradeDirs;
use komrade_machine::prelude::*;
use std::path::PathBuf;

/// Arguments for the config view command.
#[derive(Args)]
pub struct ConfigViewArgs {
    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for ConfigViewArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub fn view(args: ConfigViewArgs) -> Result<(), CmdError> {
    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;
    let config = client.config();

    // Show config file locations
    if let Some(path) = &args.global.config {
        println!("Config file: {}", path.display());
    } else {
        println!("Config files:");
        let user = KomradeDirs::from_env().ok().map(|dirs| dirs.config_file());
        print_config_path("  User", user);
        print_config_path("  Repo", Some(current_repo().config_file()));
    }

    println!();
    let toml = toml::to_string_pretty(&config).expect("Config should serialize to TOML");
    println!("{toml}");
    Ok(())
}

fn print_config_path(label: &str, path: Option<PathBuf>) {
    match path {
        Some(p) if p.exists() => println!("{}: {} (found)", label, p.display()),
        Some(p) => println!("{}: {} (not found)", label, p.display()),
        None => println!("{}: <not available>", label),
    }
}
