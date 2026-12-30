//! Review's parts, as `komrade daemon` builds them and mounts review over them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use komrade_daemon::{CheckoutReporter, Control, FeatureEvent};
use komrade_events::MemoryBus;
use komrade_git::GitoxideBackend;
use komrade_github::{GitHubClient, GitHubClientConfig};
use komrade_machine::prelude::*;
use komrade_review::{ForgeHost, ReviewConfig, SourceId};
use komrade_review_git::{GitClones, GitClonesConfiguration};
use komrade_review_github::{GitHubFeed, GitHubFeedConfig, GitHubMerging};
use komrade_review_server::{ReviewContext, Titled};
use serde::Deserialize;

use crate::cmd::config::user_config_text;
use crate::error::CmdError;
use crate::runtime::Archive;

/// What the inbox calls the worktrees and sessions of this machine, and the name that source has in it.
const SESSIONS: (&str, &str) = ("sessions", "Sessions");

/// What the inbox calls GitHub.
const GITHUB: &str = "GitHub";

/// The parts of review on this machine: its worktrees and sessions for the rows,
/// GitHub alone for the pull requests, until another kind of forge has an adapter,
/// review's own clones on disk for the commits and the diffs,
/// and the archive of this daemon, in its database, for what review keeps.
struct Sources {
    row_sources: BTreeMap<SourceId, Titled<CheckoutReporter>>,
    forges: BTreeMap<ForgeHost, Titled<GitHubFeed>>,
    merging: BTreeMap<ForgeHost, GitHubMerging<GitHubClient>>,
    clones: GitClones<GitoxideBackend>,
    archive: Archive,
    keep_marks: chrono::TimeDelta,
    fetch_ahead: usize,
    keep_content: usize,
    largest_diff: usize,
}

impl ReviewContext for Sources {
    type Rows = CheckoutReporter;
    type Forge = GitHubFeed;
    type Merging = GitHubMerging<GitHubClient>;
    type Clones = GitClones<GitoxideBackend>;
    /// The archive context of the daemon, of which review sees its own stores.
    type Stores = Archive;

    fn clones(&self) -> &GitClones<GitoxideBackend> {
        &self.clones
    }

    fn stores(&self) -> &Archive {
        &self.archive
    }

    fn row_sources(&self) -> &BTreeMap<SourceId, Titled<CheckoutReporter>> {
        &self.row_sources
    }

    fn forges(&self) -> &BTreeMap<ForgeHost, Titled<GitHubFeed>> {
        &self.forges
    }

    fn merging(&self, host: &ForgeHost) -> Option<&GitHubMerging<GitHubClient>> {
        self.merging.get(host)
    }

    fn keep_marks(&self) -> chrono::TimeDelta {
        self.keep_marks
    }

    fn fetch_ahead(&self) -> usize {
        self.fetch_ahead
    }

    fn keep_content(&self) -> usize {
        self.keep_content
    }

    fn largest_diff(&self) -> usize {
        self.largest_diff
    }
}

/// `[review]` in the user's `config.toml`. No repository's `.komrade.toml` is read for it.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct ReviewSettings {
    /// The most open pull requests read of one forge.
    pull_request_limit: u32,
    /// Of how many unread changes the pushed head is fetched before I open them. With 0 none is.
    fetch_ahead: usize,
    /// For how long the marks of a change are kept once it is gone, as `"30d"`.
    #[serde(with = "humantime_serde")]
    keep_marks: Duration,
    /// Of how many pull requests what their forge says in full is kept, the ones that were read last.
    keep_content: usize,
    /// How many bytes the diff of a finished review may have to be kept.
    largest_diff: usize,
}

impl Default for ReviewSettings {
    fn default() -> Self {
        Self {
            pull_request_limit: GitHubFeedConfig::PULL_REQUEST_LIMIT,
            fetch_ahead: ReviewConfig::FETCH_AHEAD,
            keep_marks: Duration::from_secs(
                ReviewConfig::KEEP_MARKS_DAYS.unsigned_abs() * SECONDS_A_DAY,
            ),
            keep_content: ReviewConfig::KEPT_CONTENTS,
            largest_diff: ReviewConfig::LARGEST_DIFF,
        }
    }
}

const SECONDS_A_DAY: u64 = 24 * 60 * 60;

impl ReviewSettings {
    /// The settings in the file at `config_file`. A file that is not there, or has no `[review]`, has the defaults.
    fn load(config_file: &Path) -> Result<Self, CmdError> {
        #[derive(Default, Deserialize)]
        struct UserConfig {
            #[serde(default)]
            review: ReviewSettings,
        }
        let config: UserConfig = toml::from_str(&user_config_text(config_file)?)
            .or_raise(|| CmdError::failed("`[review]` in the config cannot be read"))?;
        Ok(config.review)
    }
}

/// The same `control` plane, with review mounted over the worktrees and sessions of this machine,
/// which `checkouts` states, over GitHub's feed, over review's own clones in the directory `clones`,
/// and over the daemon's `archive`, with its events put on `bus`.
///
/// Review starts from what the archive kept of each forge, so the inbox opens with the pull requests that
/// GitHub last delivered, as of that moment, also while GitHub cannot be reached.
///
/// Nothing reaches GitHub here: the feed asks once someone follows review, and a head is fetched once someone
/// follows its change, and ahead for a few unread ones once someone follows review.
/// A fetch gets in to every forge as the user's own git does, with nothing that komrade adds: no setting says otherwise
/// yet.
/// Without an HTTP client review has no forge, and its rows have no pull request.
pub async fn mounted_on(
    control: Control,
    config_file: &Path,
    clones: PathBuf,
    archive: Archive,
    checkouts: CheckoutReporter,
    bus: MemoryBus<FeatureEvent>,
) -> Result<Control, CmdError> {
    let settings = ReviewSettings::load(config_file)?;
    let github = GitHubClientConfig::default();
    let host = ForgeHost::new(&github.host)
        .or_raise(|| CmdError::failed("GitHub's host is no host of a forge"))?;
    // The clones are review's own, so their git backend is in no repository, wherever the daemon was started.
    let clones = GitClones::new(
        GitoxideBackend::without_repository(),
        GitClonesConfiguration::new(clones),
    );
    let mut forges = BTreeMap::new();
    let mut merging = BTreeMap::new();
    // A client of its own, so that the one of the feed, which asks all day, can merge nothing.
    match GitHubClient::new(github.clone()) {
        Ok(github) => {
            merging.insert(host.clone(), GitHubMerging::new(github));
        }
        Err(error) => tracing::warn!(?error, "review cannot merge on GitHub"),
    }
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
    let keep_marks = chrono::TimeDelta::from_std(settings.keep_marks)
        .or_raise(|| CmdError::failed("`review.keep_marks` in the config is too long"))?;
    let sources = Sources {
        row_sources: BTreeMap::from([(SourceId::new(id), Titled::new(title, checkouts))]),
        forges,
        merging,
        clones,
        archive,
        keep_marks,
        fetch_ahead: settings.fetch_ahead,
        keep_content: settings.keep_content,
        largest_diff: settings.largest_diff,
    };
    control
        .with_review(sources, bus)
        .await
        .or_raise(|| CmdError::failed("Failed to mount review"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: u32 = 50;
    const A_WEEK: u64 = 7;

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
                pull_request_limit: LIMIT,
                ..ReviewSettings::default()
            }
        );
    }

    #[test]
    fn review_reads_how_many_heads_it_fetches_ahead_from_its_table() {
        let dir = tempfile::tempdir().unwrap();
        let config_file = dir.path().join("config.toml");
        std::fs::write(&config_file, "[review]\nfetch_ahead = 3\n").unwrap();

        assert_eq!(
            ReviewSettings::load(&config_file).unwrap(),
            ReviewSettings {
                fetch_ahead: 3,
                ..ReviewSettings::default()
            }
        );
    }

    #[test]
    fn review_reads_how_large_a_diff_it_keeps_from_its_table() {
        let dir = tempfile::tempdir().unwrap();
        let config_file = dir.path().join("config.toml");
        std::fs::write(&config_file, "[review]\nlargest_diff = 1024\n").unwrap();

        assert_eq!(
            ReviewSettings::load(&config_file).unwrap().largest_diff,
            1024
        );
    }

    #[test]
    fn review_reads_for_how_long_it_keeps_marks_from_its_table() {
        let dir = tempfile::tempdir().unwrap();
        let config_file = dir.path().join("config.toml");
        std::fs::write(
            &config_file,
            format!("[review]\nkeep_marks = \"{A_WEEK}d\"\n"),
        )
        .unwrap();
        let a_week = Duration::from_secs(A_WEEK * SECONDS_A_DAY);

        assert_eq!(
            ReviewSettings::load(&config_file).unwrap().keep_marks,
            a_week
        );
    }

    #[test]
    fn review_reads_of_how_many_pull_requests_it_keeps_the_content_from_its_table() {
        let dir = tempfile::tempdir().unwrap();
        let config_file = dir.path().join("config.toml");
        std::fs::write(&config_file, "[review]\nkeep_content = 7\n").unwrap();

        let settings = ReviewSettings::load(&config_file).unwrap();

        assert_eq!(settings.keep_content, 7);
        assert_eq!(ReviewSettings::default().keep_content, 50);
    }

    #[test]
    fn a_limit_that_is_no_number_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let config_file = dir.path().join("config.toml");
        std::fs::write(&config_file, "[review]\npull_request_limit = \"many\"\n").unwrap();

        assert!(ReviewSettings::load(&config_file).is_err());
    }
}
