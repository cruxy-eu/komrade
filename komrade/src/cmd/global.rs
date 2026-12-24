//! Global CLI arguments shared across all commands.

use clap::Args;
use komrade_dirs::{KomradeDirs, RepoDir};
use komrade_machine::ConfigResolver;
use komrade_machine::client::{Client, ClientError, DefaultContext};
use komrade_machine::prelude::*;
use std::path::{Path, PathBuf};

/// Parse a git config option in the format "key=value".
pub fn parse_git_config(s: &str) -> std::result::Result<(String, String), String> {
    let pos = s.find('=').ok_or_else(|| {
        format!(
            "invalid git config format: expected 'key=value', got '{}'",
            s
        )
    })?;
    Ok((s[..pos].to_string(), s[pos + 1..].to_string()))
}

/// Global arguments available to all commands.
#[derive(Args, Clone, Default)]
pub struct GlobalArgs {
    /// Path to config file
    #[arg(short, long, global = true)]
    pub config: Option<PathBuf>,

    /// Git config override (key=value), can be repeated
    #[arg(long = "git-config", value_parser = parse_git_config, global = true)]
    pub git_config: Vec<(String, String)>,
}

impl GlobalArgs {
    pub fn client(&self) -> Result<Client<DefaultContext>, ClientError> {
        let dirs = KomradeDirs::from_env().or_raise(|| ClientError::ConfigFailed)?;
        let config = self.config(&dirs, &current_repo())?;
        Client::from_config(config, &dirs)
    }

    /// A client for the repository containing `worktree`, wherever komrade runs from.
    pub fn client_in(&self, worktree: &Path) -> Result<Client<DefaultContext>, ClientError> {
        let dirs = KomradeDirs::from_env().or_raise(|| ClientError::ConfigFailed)?;
        let config = self.config(&dirs, &RepoDir::new(worktree))?;
        Client::from_config_in(config, &dirs, worktree)
    }

    /// The configuration of the repository komrade runs in, with what was set on the command line.
    pub fn config_here(&self, dirs: &KomradeDirs) -> Result<Config, ClientError> {
        self.config(dirs, &current_repo())
    }

    fn config(&self, dirs: &KomradeDirs, repo: &RepoDir) -> Result<Config, ClientError> {
        let mut config = ConfigResolver::load(self.config.clone(), dirs, repo)
            .or_raise(|| ClientError::ConfigFailed)?;
        if !self.git_config.is_empty() {
            config.git = config.git.merge(&self.git_config);
        }
        Ok(config)
    }
}

/// The repository komrade runs in: the current directory.
pub fn current_repo() -> RepoDir {
    RepoDir::new(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// Trait for command args that contain global arguments.
pub trait HasGlobalArgs {
    fn global(&self) -> &GlobalArgs;
}

/// Trait to create a Client from command args.
pub trait ToClient {
    fn client(&self) -> Result<Client<DefaultContext>, ClientError>;
}

impl<T: HasGlobalArgs> ToClient for T {
    fn client(&self) -> Result<Client<DefaultContext>, ClientError> {
        self.global().client()
    }
}
