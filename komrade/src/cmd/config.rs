use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, current_repo};
use clap::Args;
use komrade_dirs::KomradeDirs;
use komrade_machine::prelude::*;
use std::path::{Path, PathBuf};

/// Arguments for the config view command.
#[derive(Args)]
pub struct ConfigViewArgs {
    #[command(flatten)]
    pub global: GlobalArgs,
}

pub fn view(args: ConfigViewArgs) -> Result<(), CmdError> {
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let config = args
        .global
        .config_here(&dirs)
        .or_raise(|| CmdError::failed("Failed to load config"))?;

    // Show config file locations
    if let Some(path) = &args.global.config {
        println!("Config file: {}", path.display());
    } else {
        println!("Config files:");
        print_config_path("  User", Some(dirs.config_file()));
        print_config_path("  Repo", Some(current_repo().config_file()));
    }

    println!();
    let toml = toml::to_string_pretty(&config).expect("Config should serialize to TOML");
    println!("{toml}");
    Ok(())
}

/// The text of the user's config at `config_file`, which is empty when it is not there.
pub(super) fn user_config_text(config_file: &Path) -> Result<String, CmdError> {
    match std::fs::read_to_string(config_file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        read => read.or_raise(|| CmdError::failed("Failed to read the config")),
    }
}

fn print_config_path(label: &str, path: Option<PathBuf>) {
    match path {
        Some(p) if p.exists() => println!("{}: {} (found)", label, p.display()),
        Some(p) => println!("{}: {} (not found)", label, p.display()),
        None => println!("{}: <not available>", label),
    }
}
