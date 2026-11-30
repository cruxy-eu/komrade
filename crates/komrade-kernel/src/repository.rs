use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A repository on a forge: its host, its owner and its name, as `github.com/cruxy-eu/komrade`.
///
/// It is the same from every machine, whatever the path of a clone.
/// Case does not matter, so every part is held in lower case.
///
/// The owner is everything between the host and the name.
/// On a forge with nested groups that is more than one segment: `gitlab.com/acme/tools/widgets`
/// has the owner `acme/tools` and the name `widgets`.
///
/// The port and the user of a remote's URL name no part of it: an SSH and an HTTPS remote
/// of one repository are one repository, also when the forge serves them on other ports.
///
/// Its text is `host/owner/name`, which [`FromStr`] reads back and which is also its serde form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Repository {
    host: String,
    owner: String,
    name: String,
}

/// What can be wrong with the text of a [`Repository`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RepositoryError {
    #[error("a repository is not empty")]
    Empty,
    #[error("`{text}` is a path on this machine, and names no repository")]
    Local { text: String },
    #[error("`{text}` is written for `{scheme}`, which names no repository on a forge")]
    UnsupportedScheme { text: String, scheme: String },
    #[error("`{text}` names no host")]
    NoHost { text: String },
    #[error("`{text}` names no owner and name")]
    NoOwner { text: String },
    #[error("`{text}` holds a space")]
    HasSpace { text: String },
}

/// The schemes of a URL that git reaches a forge with.
const SCHEMES: [&str; 6] = ["https", "http", "ssh", "git", "git+ssh", "ssh+git"];

/// The suffix that a remote's URL may end in, and that names no part of the repository.
const GIT_SUFFIX: &str = ".git";

impl Repository {
    /// The repository that the URL of a remote names.
    ///
    /// It reads URLs for HTTPS, SSH and git, as `https://github.com/cruxy-eu/komrade.git`,
    /// and the scp-like form of SSH, as `git@github.com:cruxy-eu/komrade.git`.
    /// A path or a `file://` URL is a clone on this machine, and names no repository.
    pub fn from_remote_url(url: &str) -> Result<Self, RepositoryError> {
        let text = url.trim();
        if text.is_empty() {
            return Err(RepositoryError::Empty);
        }
        if text.chars().any(char::is_whitespace) {
            return Err(RepositoryError::HasSpace { text: text.into() });
        }
        if let Some((scheme, rest)) = text.split_once("://") {
            let scheme = scheme.to_lowercase();
            if scheme == "file" {
                return Err(RepositoryError::Local { text: text.into() });
            }
            if !SCHEMES.contains(&scheme.as_str()) {
                return Err(RepositoryError::UnsupportedScheme {
                    text: text.into(),
                    scheme,
                });
            }
            let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
            return Self::from_parts(text, host_of(authority), path);
        }
        let scp_like = text.split_once(':').filter(|(host, _)| !host.contains('/'));
        match scp_like {
            Some((authority, path)) if !text.starts_with(['/', '.', '~']) => {
                Self::from_parts(text, host_of(authority), path)
            }
            _ => Err(RepositoryError::Local { text: text.into() }),
        }
    }

    /// The host of its forge, as `github.com`.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Its owner, as `cruxy-eu`, or `acme/tools` for a nested group.
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// Its name, as `komrade`.
    pub fn name(&self) -> &str {
        &self.name
    }

    fn from_parts(text: &str, host: &str, path: &str) -> Result<Self, RepositoryError> {
        if host.is_empty() {
            return Err(RepositoryError::NoHost { text: text.into() });
        }
        let path = path.trim_end_matches('/');
        let path = match path.len().checked_sub(GIT_SUFFIX.len()) {
            Some(end) if path[end..].eq_ignore_ascii_case(GIT_SUFFIX) => &path[..end],
            _ => path,
        };
        let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        let [owner @ .., name] = segments.as_slice() else {
            return Err(RepositoryError::NoOwner { text: text.into() });
        };
        if owner.is_empty() {
            return Err(RepositoryError::NoOwner { text: text.into() });
        }
        Ok(Self {
            host: host.to_lowercase(),
            owner: owner.join("/").to_lowercase(),
            name: name.to_lowercase(),
        })
    }
}

/// The host of the authority of a URL, without its user and its port.
fn host_of(authority: &str) -> &str {
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    match host.strip_prefix('[') {
        Some(bracketed) => bracketed.split_once(']').map_or(bracketed, |(ip, _)| ip),
        None => host.split_once(':').map_or(host, |(name, _)| name),
    }
}

impl FromStr for Repository {
    type Err = RepositoryError;

    /// Reads the text that [`Display`](fmt::Display) writes: `host/owner/name`.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        if text.is_empty() {
            return Err(RepositoryError::Empty);
        }
        if text.chars().any(char::is_whitespace) {
            return Err(RepositoryError::HasSpace { text: text.into() });
        }
        let (host, path) = text.split_once('/').unwrap_or((text, ""));
        Self::from_parts(text, host, path)
    }
}

impl TryFrom<String> for Repository {
    type Error = RepositoryError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Repository> for String {
    fn from(repository: Repository) -> Self {
        repository.to_string()
    }
}

impl fmt::Display for Repository {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}/{}", self.host, self.owner, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED: &str = "example.com/acme/widgets";
    const EXPECTED_URL: &str = "https://example.com/acme/widgets.git";

    fn read(url: &str) -> String {
        Repository::from_remote_url(url).unwrap().to_string()
    }

    #[test]
    fn reads_https_and_ssh_remotes_as_one_repository() {
        for url in [
            "https://example.com/acme/widgets.git",
            "https://example.com/acme/widgets",
            "https://example.com/acme/widgets/",
            "http://example.com/acme/widgets",
            "ssh://git@example.com/acme/widgets.git",
            "ssh://git@example.com:2222/acme/widgets.git",
            "git+ssh://git@example.com/acme/widgets",
            "git://example.com/acme/widgets.git",
            "git@example.com:acme/widgets.git",
            "example.com:acme/widgets",
            "https://user:token@example.com:8443/acme/widgets.git",
        ] {
            assert_eq!(read(url), EXPECTED, "{url}");
        }
    }

    #[test]
    fn case_and_the_git_suffix_do_not_matter() {
        assert_eq!(read("git@Example.COM:Acme/Widgets.GIT"), EXPECTED);
    }

    #[test]
    fn a_nested_group_is_part_of_the_owner() {
        let repository =
            Repository::from_remote_url("git@example.com:acme/tools/widgets.git").unwrap();
        assert_eq!(repository.host(), "example.com");
        assert_eq!(repository.owner(), "acme/tools");
        assert_eq!(repository.name(), "widgets");
        assert_eq!(repository.to_string().parse::<Repository>(), Ok(repository));
    }

    #[test]
    fn a_path_on_this_machine_names_no_repository() {
        for url in [
            "/srv/git/widgets.git",
            "./widgets",
            "../widgets",
            "~/git/widgets",
            "file:///srv/git/widgets.git",
            "widgets",
        ] {
            assert!(
                matches!(
                    Repository::from_remote_url(url),
                    Err(RepositoryError::Local { .. })
                ),
                "{url}"
            );
        }
    }

    #[test]
    fn says_what_is_missing() {
        assert_eq!(Repository::from_remote_url(""), Err(RepositoryError::Empty));
        assert!(matches!(
            Repository::from_remote_url("https://example.com/widgets"),
            Err(RepositoryError::NoOwner { .. })
        ));
        assert!(matches!(
            Repository::from_remote_url("https:///acme/widgets"),
            Err(RepositoryError::NoHost { .. })
        ));
        assert!(matches!(
            Repository::from_remote_url("ftp://example.com/acme/widgets"),
            Err(RepositoryError::UnsupportedScheme { .. })
        ));
        assert!(matches!(
            Repository::from_remote_url("git@example.com:acme/my widgets"),
            Err(RepositoryError::HasSpace { .. })
        ));
    }

    #[test]
    fn its_text_reads_back() {
        let repository: Repository = EXPECTED.parse().unwrap();
        assert_eq!(
            repository,
            Repository::from_remote_url(EXPECTED_URL).unwrap()
        );
        assert!(matches!(
            "example.com/widgets".parse::<Repository>(),
            Err(RepositoryError::NoOwner { .. })
        ));
    }

    #[test]
    fn serializes_as_its_text() {
        let repository: Repository = EXPECTED.parse().unwrap();
        let json = serde_json::to_string(&repository).unwrap();
        assert_eq!(json, format!("\"{EXPECTED}\""));
        assert_eq!(
            serde_json::from_str::<Repository>(&json).unwrap(),
            repository
        );
        assert!(serde_json::from_str::<Repository>("\"widgets\"").is_err());
    }
}
