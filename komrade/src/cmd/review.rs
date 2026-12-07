//! Review's parts, as `komrade daemon` builds them and mounts review over them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use komrade_control_server::ControlServerConfiguration;
use komrade_daemon::{CheckoutReporter, Control};
use komrade_events::MemoryBus;
use komrade_git::GitoxideBackend;
use komrade_github::{GitHubClient, GitHubClientConfig};
use komrade_machine::prelude::*;
use komrade_review::{ForgeHost, SourceId};
use komrade_review_git::{GitClones, GitClonesConfiguration};
use komrade_review_github::{GitHubFeed, GitHubFeedConfig};
use komrade_review_server::{ReviewContext, Titled};
use komrade_workspace_sqlite::SqliteWorkspace;
use serde::Deserialize;

use crate::cmd::CmdError;

/// What the inbox calls the worktrees and sessions of this machine, and the name that source has in it.
const SESSIONS: (&str, &str) = ("sessions", "Sessions");

/// What the inbox calls GitHub.
const GITHUB: &str = "GitHub";

/// The parts of review on this machine: its worktrees and sessions for the rows,
/// GitHub alone for the pull requests, until another kind of forge has an adapter,
/// review's own clones on disk for the commits and the diffs,
/// and the workspace of this daemon, in its database, for what review keeps.
struct Sources {
    row_sources: BTreeMap<SourceId, Titled<CheckoutReporter>>,
    forges: BTreeMap<ForgeHost, Titled<GitHubFeed>>,
    clones: GitClones<GitoxideBackend>,
    workspace: SqliteWorkspace,
}

impl ReviewContext for Sources {
    type Rows = CheckoutReporter;
    type Forge = GitHubFeed;
    type Clones = GitClones<GitoxideBackend>;
    /// The workspace context of the daemon, of which review sees its own stores.
    type Stores = SqliteWorkspace;

    fn clones(&self) -> &GitClones<GitoxideBackend> {
        &self.clones
    }

    fn stores(&self) -> &SqliteWorkspace {
        &self.workspace
    }

    fn row_sources(&self) -> &BTreeMap<SourceId, Titled<CheckoutReporter>> {
        &self.row_sources
    }

    fn forges(&self) -> &BTreeMap<ForgeHost, Titled<GitHubFeed>> {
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

/// The control plane of the daemon, with review mounted over the worktrees and sessions of this machine,
/// which `checkouts` states, over GitHub's feed, over review's own clones in the directory `clones`,
/// and over the workspace in the database file `workspace`.
///
/// Review starts from what the workspace kept of each forge, so the inbox opens with the pull requests that
/// GitHub last delivered, as of that moment, also while GitHub cannot be reached.
/// A workspace that cannot be opened is an error: the daemon does not run with nowhere to keep what it must not lose.
///
/// Nothing reaches GitHub here: the feed asks once someone follows review, and a head is fetched once someone
/// follows its change. A fetch gets in to every forge as the user's own git does, with nothing that komrade adds:
/// no setting says otherwise yet.
/// Without an HTTP client review has no forge, and its rows have no pull request.
pub async fn control(
    config_file: &Path,
    clones: PathBuf,
    workspace: &Path,
    checkouts: CheckoutReporter,
) -> Result<Control, CmdError> {
    let settings = ReviewSettings::load(config_file)?;
    let workspace = SqliteWorkspace::open(workspace).await.or_raise(|| {
        CmdError::failed(format!(
            "The workspace at {} cannot be opened",
            workspace.display()
        ))
    })?;
    let github = GitHubClientConfig::default();
    let host = ForgeHost::new(&github.host)
        .or_raise(|| CmdError::failed("GitHub's host is no host of a forge"))?;
    // The clones are review's own, so their git backend is in no repository, wherever the daemon was started.
    let clones = GitClones::new(
        GitoxideBackend::without_repository(),
        GitClonesConfiguration::new(clones),
    );
    let mut forges = BTreeMap::new();
    match GitHubClient::new(github) {
        Ok(github) => {
            let config = GitHubFeedConfig {
                pull_request_limit: settings.pull_request_limit,
                ..GitHubFeedConfig::new(host.clone())
            };
            let feed = GitHubFeed::start(github, config);
            forges.insert(host, Titled::new(GITHUB, feed));
        }
        Err(error) => tracing::warn!(?error, "review runs without GitHub"),
    }
    let (id, title) = SESSIONS;
    let sources = Sources {
        row_sources: BTreeMap::from([(SourceId::new(id), Titled::new(title, checkouts))]),
        forges,
        clones,
        workspace,
    };
    Control::with_review(
        ControlServerConfiguration::default(),
        sources,
        MemoryBus::default(),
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
