use std::path::PathBuf;

use crate::Error;
use clap::Args;

/// Arguments for the init command.
#[derive(Args)]
pub struct InitArgs {
    /// Overwrite existing config file
    #[arg(short, long)]
    pub force: bool,
}

const DEFAULT_CONFIG: &str = r#"# Komrade configuration
# See https://github.com/cruxy-eu/komrade for documentation

[branch]
# Valid component names for branch naming (e.g., "api", "ui", "core")
# components = []

# Default branch type when none specified
# default_type = "feat"

[tmux]
# Commands to run when creating a new tmux window
# on_create = ["nvim ."]

# Inline KDL layout (mutually exclusive with layout_file)
# layout = """
# layout {
#     pane split_direction="vertical" {
#         pane command="npm run dev" size="30%"
#         pane
#     }
# }
# """

# Path to external KDL layout file
# layout_file = "layout.kdl"

[worktree]
# Default directory for new worktrees (relative to current worktree)
# default_target = ".."

# Rules for placing worktrees based on branch patterns
# [[worktree.rules]]
# pattern = "release/*"
# target = "~/releases"

# Copy files from source worktree to new worktrees
# [worktree.copy]
# include = [".envrc", ".env.local"]
# exclude = []
"#;

pub fn init(args: InitArgs) -> Result<(), Error> {
    let config_path = PathBuf::from(".komrade.toml");

    if config_path.exists() && !args.force {
        println!("Config file already exists: {}", config_path.display());
        println!("Use --force to overwrite");
        return Ok(());
    }

    std::fs::write(&config_path, DEFAULT_CONFIG)
        .map_err(|e| komrade_core::config::ConfigError::ReadError(e))?;

    println!("Created {}", config_path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_core::config::Config;

    #[test]
    fn default_config_is_valid_toml() {
        toml::from_str::<Config>(DEFAULT_CONFIG)
            .expect("DEFAULT_CONFIG should be valid TOML that parses into Config");
    }
}
