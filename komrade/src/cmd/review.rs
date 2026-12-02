//! Review's parts, as `komrade daemon` builds them and mounts review over them.

use std::collections::BTreeMap;
use std::path::Path;

use komrade_control_server::ControlServerConfiguration;
use komrade_daemon::{Control, FeatureEvent};
use komrade_events::Bus;
use komrade_github::{GitHubClient, GitHubClientConfig};
use komrade_machine::prelude::*;
use komrade_review::ForgeHost;
use komrade_review_github::{GitHubFeed, GitHubFeedConfig};
use komrade_review_server::ReviewContext;
use serde::Deserialize;

use crate::cmd::CmdError;

/// The forges of this machine: GitHub alone, until another kind of forge has an adapter.
struct Forges {
    forges: BTreeMap<ForgeHost, GitHubFeed>,
}

impl ReviewContext for Forges {
    type Forge = GitHubFeed;

    fn forges(&self) -> &BTreeMap<ForgeHost, GitHubFeed> {
        &self.forges
    }
}

/// `[review]` in the user's `config.toml`. No repository's `.komrade.toml` is read for it.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct ReviewSettings {
    /// The most open pull requests read of one forge.
    pull_request_limit: u32,
}

impl Default for ReviewSettings {
    fn default() -> Self {
        Self {
            pull_request_limit: GitHubFeedConfig::PULL_REQUEST_LIMIT,
        }
    }
}

impl ReviewSettings {
    /// The settings in the file at `config_file`. A file that is not there, or has no `[review]`, has the defaults.
    fn load(config_file: &Path) -> Result<Self, CmdError> {
        #[derive(Default, Deserialize)]
        struct UserConfig {
            #[serde(default)]
            review: ReviewSettings,
        }
        let text = match std::fs::read_to_string(config_file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => {
                return Err(error).or_raise(|| CmdError::failed("Failed to read the config"));
            }
        };
        let config: UserConfig = toml::from_str(&text)
            .or_raise(|| CmdError::failed("`[review]` in the config cannot be read"))?;
        Ok(config.review)
    }
}

/// The control plane of the daemon, with review mounted over GitHub's feed, and its events routed over `bus`.
///
/// Nothing reaches GitHub here: the feed asks once someone follows review.
/// Without an HTTP client review has no forge, and its rows have no pull request.
pub async fn control<B: Bus<Event = FeatureEvent>>(
    config_file: &Path,
    bus: B,
) -> Result<Control, CmdError> {
    let settings = ReviewSettings::load(config_file)?;
    let github = GitHubClientConfig::default();
    let host = ForgeHost::new(&github.host)
        .or_raise(|| CmdError::failed("GitHub's host is no host of a forge"))?;
    let mut forges = BTreeMap::new();
    match GitHubClient::new(github) {
        Ok(github) => {
            let config = GitHubFeedConfig {
                pull_request_limit: settings.pull_request_limit,
                ..GitHubFeedConfig::new(host.clone())
            };
            forges.insert(host, GitHubFeed::start(github, config));
        }
        Err(error) => tracing::warn!(?error, "review runs without GitHub"),
    }
    Control::with_review(
        ControlServerConfiguration::default(),
        Forges { forges },
        bus,
    )
    .await
    .or_raise(|| CmdError::failed("Failed to mount review"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: u32 = 50;

    #[test]
    fn review_has_its_defaults_without_a_config_and_without_its_table() {
        let dir = tempfile::tempdir().unwrap();
        let config_file = dir.path().join("config.toml");

        assert_eq!(
            ReviewSettings::load(&config_file).unwrap(),
            ReviewSettings::default()
        );

        std::fs::write(&config_file, "[daemon]\nidle_after = \"15m\"\n").unwrap();
        assert_eq!(
            ReviewSettings::load(&config_file).unwrap(),
            ReviewSettings::default()
        );
    }

    #[test]
    fn review_reads_its_limit_from_its_table() {
        let dir = tempfile::tempdir().unwrap();
        let config_file = dir.path().join("config.toml");
        std::fs::write(
            &config_file,
            format!("[review]\npull_request_limit = {LIMIT}\n"),
        )
        .unwrap();

        assert_eq!(
            ReviewSettings::load(&config_file).unwrap(),
            ReviewSettings {
                pull_request_limit: LIMIT
            }
        );
    }

    #[test]
    fn a_limit_that_is_no_number_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let config_file = dir.path().join("config.toml");
        std::fs::write(&config_file, "[review]\npull_request_limit = \"many\"\n").unwrap();

        assert!(ReviewSettings::load(&config_file).is_err());
    }
}
