//! Global CLI arguments shared across all commands.

use clap::Args;
use komrade_dirs::{KomradeDirs, RepoDir};
use komrade_machine::ConfigResolver;
use komrade_machine::client::{Client, ClientError};
use komrade_machine::prelude::*;
use komrade_session::SessionsEvent;
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;

use crate::error::CmdError;
use crate::runtime::{Machine, SessionRecords};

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
    /// The client of a daemon for the repository containing `worktree`, wherever komrade runs from, over the `sessions` of
    /// that daemon. It tells `told` what happened to one of them.
    pub fn client_in(
        &self,
        sessions: SessionRecords,
        told: mpsc::UnboundedSender<SessionsEvent>,
        worktree: &Path,
    ) -> Result<Client<Machine>, ClientError> {
        let dirs = KomradeDirs::from_env().or_raise(|| ClientError::ConfigFailed)?;
        let config = self.config(&dirs, &RepoDir::new(worktree))?;
        let machine = Machine::new(config, sessions, told, Some(worktree));
        Ok(Client::new(machine))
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

/// The directory I am in, as it is on disk.
pub fn here() -> Result<PathBuf, CmdError> {
    std::env::current_dir()
        .and_then(|here| here.canonicalize())
        .or_raise(|| CmdError::failed("The directory you are in cannot be read"))
}
