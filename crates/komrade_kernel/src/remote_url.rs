use std::fmt;
use std::str::FromStr;

use crate::{Repository, RepositoryError};

/// The URL that git reaches a [`Repository`] at, as `git@github.com:cruxy-eu/komrade.git`.
///
/// It holds no secret: the user and the password of an `https`, `http` or `git` URL are dropped as it is read, and so
/// is the password of an `ssh` one, whose user stays because it is part of the address.
/// The case, the port and the suffix `.git` stay as they were written, because a forge may care.
///
/// A path or a `file://` URL is a clone on this machine, and is refused.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RemoteUrl {
    text: String,
    /// Where the owner starts in `text`. What is before it is the same for every repository of the host.
    owner_at: usize,
    repository: Repository,
}

/// What can be wrong with a [`RemoteUrl`].
///
/// None repeats the URL: it may hold a password, and what is wrong may be that this cannot be told from the rest.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoteUrlError {
    #[error("the URL of a remote is not empty")]
    Empty,
    #[error("the URL of a remote holds no space")]
    HasSpace,
    #[error("a path on this machine is no URL of a remote")]
    Local,
    #[error("the URL of a remote is one for https, http, ssh or git")]
    UnsupportedScheme,
    #[error("the URL of a remote names a repository: {error}")]
    Repository { error: RepositoryError },
}

/// The schemes of a URL that git reaches a forge with over SSH.
const SSH_SCHEMES: [&str; 3] = ["ssh", "git+ssh", "ssh+git"];

/// The other schemes of a URL that git reaches a forge with.
const OTHER_SCHEMES: [&str; 3] = ["https", "http", "git"];

/// The suffix that the URL may end in, and that names no part of the repository.
const GIT_SUFFIX: &str = ".git";

impl RemoteUrl {
    /// The URL of `repository` over SSH, as most forges have it: `git@github.com:cruxy-eu/komrade.git`.
    ///
    /// A host that is an IPv6 address has `:` in it, and needs the longer form: `ssh://git@[::1]/cruxy-eu/komrade.git`.
    pub fn ssh(repository: &Repository) -> Self {
        let host = repository.host();
        let before = if host.contains(':') {
            format!("ssh://git@[{host}]/")
        } else {
            format!("git@{host}:")
        };
        Self::over(&before, repository, GIT_SUFFIX)
    }

    /// The URL of `repository` in the form of this one: with its scheme, its user, its port and its suffix.
    /// None when `repository` is on another host.
    pub fn in_same_form(&self, repository: &Repository) -> Option<Self> {
        let suffix = &self.text[without_suffix(&self.text).len()..];
        (self.repository.host() == repository.host()).then(|| {
            Self::over(
                &self.text[..self.owner_at],
                repository,
                suffix.trim_end_matches('/'),
            )
        })
    }

    /// The repository it reaches.
    pub fn repository(&self) -> &Repository {
        &self.repository
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    fn over(host: &str, repository: &Repository, suffix: &str) -> Self {
        Self {
            text: format!("{host}{}/{}{suffix}", repository.owner(), repository.name()),
            owner_at: host.len(),
            repository: repository.clone(),
        }
    }
}

impl FromStr for RemoteUrl {
    type Err = RemoteUrlError;

    /// Reads URLs for HTTPS, SSH and git, as `https://github.com/cruxy-eu/komrade.git`, and the scp-like form of SSH,
    /// as `git@github.com:cruxy-eu/komrade.git`.
    fn from_str(url: &str) -> Result<Self, Self::Err> {
        let text = url.trim();
        if text.is_empty() {
            return Err(RemoteUrlError::Empty);
        }
        if text.chars().any(char::is_whitespace) {
            return Err(RemoteUrlError::HasSpace);
        }
        let (mut before, authority, path) = if let Some((scheme, rest)) = text.split_once("://") {
            let scheme = scheme.to_lowercase();
            if scheme == "file" {
                return Err(RemoteUrlError::Local);
            }
            let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
            let public = if SSH_SCHEMES.contains(&scheme.as_str()) {
                without_password(authority)
            } else if OTHER_SCHEMES.contains(&scheme.as_str()) {
                without_user(authority).to_owned()
            } else {
                return Err(RemoteUrlError::UnsupportedScheme);
            };
            (format!("{scheme}://{public}/"), authority, path)
        } else {
            let scp_like = text
                .split_once(':')
                .filter(|(host, _)| !host.contains('/') && !text.starts_with(['.', '~']));
            let Some((authority, path)) = scp_like else {
                return Err(RemoteUrlError::Local);
            };
            // `ext::command` has git start a program, and reaches no host.
            if path.starts_with(':') {
                return Err(RemoteUrlError::UnsupportedScheme);
            }
            (format!("{authority}:"), authority, path)
        };
        let owner = path.trim_start_matches('/');
        before.push_str(&path[..path.len() - owner.len()]);
        Ok(Self {
            repository: Repository::from_parts(host_of(authority), owner)
                .map_err(|error| RemoteUrlError::Repository { error })?,
            owner_at: before.len(),
            text: before + owner,
        })
    }
}

/// `path` without the `/` and the `.git` that it may end in.
pub(crate) fn without_suffix(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    match path.len().checked_sub(GIT_SUFFIX.len()) {
        Some(end)
            if path
                .get(end..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(GIT_SUFFIX)) =>
        {
            &path[..end]
        }
        _ => path,
    }
}

/// The host and the port of the authority of a URL.
fn without_user(authority: &str) -> &str {
    authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
}

/// The authority of a URL with its user, and without the password that may follow that.
fn without_password(authority: &str) -> String {
    match authority.rsplit_once('@') {
        Some((user, host)) => {
            let user = user.split_once(':').map_or(user, |(user, _)| user);
            format!("{user}@{host}")
        }
        None => authority.to_owned(),
    }
}

/// The host of the authority of a URL, without its user and its port.
fn host_of(authority: &str) -> &str {
    let host = without_user(authority);
    match host.strip_prefix('[') {
        Some(bracketed) => bracketed.split_once(']').map_or(bracketed, |(ip, _)| ip),
        None => host.split_once(':').map_or(host, |(name, _)| name),
    }
}

impl fmt::Display for RemoteUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NamedRepository;

    fn url(text: &str) -> RemoteUrl {
        text.parse().expect("the URL of a remote")
    }

    #[test]
    fn it_keeps_how_it_was_written_and_no_secret() {
        for (written, kept) in [
            (
                "git@example.com:Acme/Widgets.git",
                "git@example.com:Acme/Widgets.git",
            ),
            (
                "https://example.com:8443/acme/widgets",
                "https://example.com:8443/acme/widgets",
            ),
            (
                "https://tom:token@example.com/acme/widgets.git",
                "https://example.com/acme/widgets.git",
            ),
            (
                "https://token@example.com/acme/widgets.git",
                "https://example.com/acme/widgets.git",
            ),
            (
                "ssh://git:secret@example.com:2222/acme/widgets.git",
                "ssh://git@example.com:2222/acme/widgets.git",
            ),
        ] {
            assert_eq!(url(written).as_str(), kept, "{written}");
            assert_eq!(
                url(written).repository().to_string(),
                "example.com/acme/widgets"
            );
        }
    }

    #[test]
    fn another_repository_of_its_host_has_a_url_in_its_form() {
        let docs: Repository = "example.com/acme/tools/docs".parse().expect("a repository");
        for (one, other) in [
            (
                "git@example.com:acme/widgets.git",
                "git@example.com:acme/tools/docs.git",
            ),
            (
                "ssh://git@example.com:2222/acme/widgets",
                "ssh://git@example.com:2222/acme/tools/docs",
            ),
            (
                "https://tom:token@example.com/acme/widgets.git/",
                "https://example.com/acme/tools/docs.git",
            ),
        ] {
            assert_eq!(url(one).in_same_form(&docs), Some(url(other)), "{one}");
        }
        assert_eq!(
            url("git@other.com:acme/widgets.git").in_same_form(&docs),
            None
        );
    }

    #[test]
    fn a_repository_has_a_url_over_ssh() {
        let widgets: Repository = "example.com/acme/widgets".parse().expect("a repository");

        assert_eq!(
            RemoteUrl::ssh(&widgets),
            url("git@example.com:acme/widgets.git")
        );
        let by_address: Repository = "::1/acme/widgets".parse().expect("a repository");
        assert_eq!(
            RemoteUrl::ssh(&by_address),
            url("ssh://git@[::1]/acme/widgets.git")
        );
    }

    #[test]
    fn says_why_a_text_is_no_url_of_a_remote() {
        let repository = |error| RemoteUrlError::Repository { error };
        for (text, error) in [
            ("", RemoteUrlError::Empty),
            ("git@example.com:acme/my widgets", RemoteUrlError::HasSpace),
            ("../acme/widgets", RemoteUrlError::Local),
            ("file:///srv/widgets", RemoteUrlError::Local),
            (
                "ftp://example.com/acme/widgets",
                RemoteUrlError::UnsupportedScheme,
            ),
            ("ext::run/acme/widgets", RemoteUrlError::UnsupportedScheme),
            ("https:///acme/widgets", repository(RepositoryError::NoHost)),
            (
                "https://example.com/widgets",
                repository(RepositoryError::NoOwner),
            ),
        ] {
            assert_eq!(text.parse::<RemoteUrl>(), Err(error), "{text}");
        }
    }

    #[test]
    fn a_secret_is_in_no_url_and_in_no_error() {
        for text in [
            "https://tom:hunter2@example.com/acme/widgets",
            "https://hunter2@example.com/acme/widgets",
            "ssh://tom:hunter2@example.com/acme/widgets",
            "https://tom:hunter2@example.com/widgets",
            "https://tom:hunter2@example.com/acme/my widgets",
            "https://tom:/hunter2@example.com/acme/widgets",
            "https://example.com/acme/widgets?private_token=hunter2",
            "ftp://tom:hunter2@example.com/acme/widgets",
            "tom:hunter2@example.com:acme/widgets",
            "tom:hunter2://example.com/acme/widgets",
            "hunter2@example.com/acme/widgets",
        ] {
            let url = text.parse::<RemoteUrl>();
            let named = text.parse::<NamedRepository>();
            let said = [
                format!("{url:?}"),
                url.map_or_else(|error| error.to_string(), |url| url.to_string()),
                format!("{named:?}"),
                named.map_or_else(|error| error.to_string(), |named| named.to_string()),
            ];
            assert!(!said.concat().contains("hunter2"), "{text}: {said:?}");
        }
    }
}
