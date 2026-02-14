//! Global CLI arguments shared across all commands.

use clap::Args;
use komrade_core::client::{ClientError, DefaultContext, KomradeClient};
use komrade_core::prelude::*;
use komrade_core::ConfigResolver;
use std::path::PathBuf;

/// Parse a git config option in the format "key=value".
pub fn parse_git_config(s: &str) -> std::result::Result<(String, String), String> {
    let pos = s
        .find('=')
        .ok_or_else(|| format!("invalid git config format: expected 'key=value', got '{}'", s))?;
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
    pub fn client(
        &self,
    ) -> Result<KomradeClient<DefaultContext>, ClientError> {
        let mut config = ConfigResolver::load(self.config.clone())
            .or_raise(|| ClientError::ConfigFailed)?;
        if !self.git_config.is_empty() {
            config.git = config.git.merge(&self.git_config);
        }
        KomradeClient::from_config(config)
    }
}

/// Trait for command args that contain global arguments.
pub trait HasGlobalArgs {
    fn global(&self) -> &GlobalArgs;
}

/// Trait to create a Client from command args.
pub trait ToClient {
    fn client(
        &self,
    ) -> Result<KomradeClient<DefaultContext>, ClientError>;
}

impl<T: HasGlobalArgs> ToClient for T {
    fn client(
        &self,
    ) -> Result<KomradeClient<DefaultContext>, ClientError> {
        self.global().client()
    }
}
