//! Where a repository is hosted.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The web address of a repository on a forge, such as
/// `https://github.com/cymo-eu/kannika`, without a trailing `/` or `.git`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct GitRepoUrl(String);

/// A text that is not a repository's web address.
#[derive(Debug, thiserror::Error)]
#[error("not a repository URL such as https://github.com/owner/repo: {0}")]
pub struct InvalidGitRepoUrl(String);

impl GitRepoUrl {
    /// The forge's host, such as `github.com`.
    pub fn host(&self) -> &str {
        let (_, rest) = self.0.split_once("://").expect("checked when parsed");
        rest.split_once('/').expect("checked when parsed").0
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for GitRepoUrl {
    type Error = InvalidGitRepoUrl;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let trimmed = text.trim_end_matches('/');
        let trimmed = trimmed.strip_suffix(".git").unwrap_or(trimmed);
        let rest = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"));
        let is_url = rest
            .and_then(|rest| rest.split_once('/'))
            .is_some_and(|(host, path)| {
                !host.is_empty()
                    && path.split('/').count() >= 2
                    && path.split('/').all(|segment| !segment.is_empty())
                    && !trimmed.contains(char::is_whitespace)
            });
        if is_url {
            Ok(Self(trimmed.to_string()))
        } else {
            Err(InvalidGitRepoUrl(text))
        }
    }
}

impl From<GitRepoUrl> for String {
    fn from(url: GitRepoUrl) -> Self {
        url.0
    }
}

impl fmt::Display for GitRepoUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<GitRepoUrl, InvalidGitRepoUrl> {
        GitRepoUrl::try_from(text.to_string())
    }

    #[test]
    fn a_repository_url_keeps_its_host_and_path() {
        let url = parse("https://github.com/cymo-eu/kannika").unwrap();
        assert_eq!(url.as_str(), "https://github.com/cymo-eu/kannika");
        assert_eq!(url.host(), "github.com");
    }

    #[test]
    fn a_trailing_slash_or_git_suffix_is_dropped() {
        assert_eq!(
            parse("https://gitlab.com/group/sub/app.git/")
                .unwrap()
                .as_str(),
            "https://gitlab.com/group/sub/app"
        );
    }

    #[test]
    fn anything_but_a_repository_url_is_refused() {
        for text in [
            "cymo-eu/kannika",
            "https://github.com",
            "https://github.com/cymo-eu",
            "https://github.com//kannika",
            "ssh://github.com/cymo-eu/kannika",
            "https://github.com/cymo eu/kannika",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }
}
