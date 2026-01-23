use clap::Args;
use komrade_core::ConfigResolver;
use std::path::PathBuf;

use crate::Error;

/// Arguments for the config view command.
#[derive(Args)]
pub struct ConfigViewArgs {
    /// Path to config file
    #[arg(short, long)]
    pub config: Option<PathBuf>,
}

pub fn view(args: ConfigViewArgs) -> Result<(), Error> {
    let config = ConfigResolver::load(args.config.clone())?;

    // Show config file locations
    if let Some(path) = &args.config {
        println!("Config file: {}", path.display());
    } else {
        println!("Config files:");
        print_config_path("  User", user_config_path());
        print_config_path("  Repo", repo_config_path());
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

fn user_config_path() -> Option<PathBuf> {
    std::env::var("XDG_CONFIG_HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| PathBuf::from(h).join(".config"))
        })
        .map(|p| p.join("komrade").join("config.toml"))
}

fn repo_config_path() -> Option<PathBuf> {
    std::env::current_dir()
        .ok()
        .map(|p| p.join(".komrade.toml"))
}
