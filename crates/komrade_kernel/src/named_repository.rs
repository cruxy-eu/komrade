use std::fmt;
use std::net::Ipv6Addr;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{RemoteUrl, RemoteUrlError, Repository, RepositoryError};

/// A [`Repository`] as I named it: by the URL of its remote, or as `host/owner/name`.
///
/// Its text is that URL or that name, which [`FromStr`] reads back and which is also its serde form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum NamedRepository {
    Url(RemoteUrl),
    Name(Repository),
}

/// What can be wrong with a [`NamedRepository`]. None repeats its text, which may hold a password.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NamedRepositoryError {
    #[error("the URL of a repository: {error}")]
    Url { error: RemoteUrlError },
    #[error("the name of a repository, as `host/owner/name`: {error}")]
    Name { error: RepositoryError },
}

impl NamedRepository {
    pub fn repository(&self) -> &Repository {
        match self {
            Self::Url(url) => url.repository(),
            Self::Name(repository) => repository,
        }
    }

    /// The URL it was named by. None when it was named without one.
    pub fn url(&self) -> Option<&RemoteUrl> {
        match self {
            Self::Url(url) => Some(url),
            Self::Name(_) => None,
        }
    }
}

impl FromStr for NamedRepository {
    type Err = NamedRepositoryError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        let host = text.split_once('/').map_or(text, |(host, _)| host);
        // An IPv6 address reads as a URL too, of the host before its first `:`.
        if host.parse::<Ipv6Addr>().is_err() {
            match text.parse() {
                Ok(url) => return Ok(Self::Url(url)),
                // To a URL, `github.com/cruxy-eu/komrade` is a path on this machine.
                Err(RemoteUrlError::Local)
                    if !text.starts_with(['/', '.', '~']) && !text.contains("://") => {}
                Err(error) => return Err(NamedRepositoryError::Url { error }),
            }
        }
        text.parse()
            .map(Self::Name)
            .map_err(|error| NamedRepositoryError::Name { error })
    }
}

impl TryFrom<String> for NamedRepository {
    type Error = NamedRepositoryError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<NamedRepository> for String {
    fn from(named: NamedRepository) -> Self {
        named.to_string()
    }
}

impl From<RemoteUrl> for NamedRepository {
    fn from(url: RemoteUrl) -> Self {
        Self::Url(url)
    }
}

impl From<Repository> for NamedRepository {
    fn from(repository: Repository) -> Self {
        Self::Name(repository)
    }
}

impl fmt::Display for NamedRepository {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Url(url) => url.fmt(f),
            Self::Name(repository) => repository.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_named_by_a_url_or_by_its_text_and_serializes_as_that() {
        let widgets: Repository = "example.com/acme/widgets".parse().expect("a repository");
        let by_address: Repository = "2001:db8::1/acme/widgets".parse().expect("a repository");
        let ssh = RemoteUrl::ssh(&widgets);

        for (text, named) in [
            ("example.com/acme/widgets", NamedRepository::from(widgets)),
            (
                "2001:db8::1/acme/widgets",
                NamedRepository::from(by_address),
            ),
            (
                "git@example.com:acme/widgets.git",
                NamedRepository::from(ssh),
            ),
        ] {
            let json = serde_json::to_string(&named).expect("written");
            assert_eq!(json, format!("\"{text}\""));
            assert_eq!(
                serde_json::from_str::<NamedRepository>(&json).expect("read"),
                named
            );
        }
    }

    #[test]
    fn a_path_on_this_machine_names_none() {
        for path in [
            "/srv/git/widgets",
            "../acme/widgets",
            "~/git/widgets",
            "file:///srv/git/widgets",
        ] {
            assert!(
                matches!(
                    path.parse::<NamedRepository>(),
                    Err(NamedRepositoryError::Url {
                        error: RemoteUrlError::Local
                    })
                ),
                "{path}"
            );
        }
        assert!("widgets".parse::<NamedRepository>().is_err());
    }
}
