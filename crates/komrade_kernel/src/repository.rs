use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::remote_url::without_suffix;
use crate::{RemoteUrl, RemoteUrlError};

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
///
/// None repeats the text: it may be a URL that was written wrong, with a password in it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RepositoryError {
    #[error("a repository is not empty")]
    Empty,
    #[error("a repository has a host")]
    NoHost,
    #[error("a repository has an owner and a name")]
    NoOwner,
    #[error("a repository holds no space")]
    HasSpace,
    /// In a URL, what is before an `@` or after a `?` may be a secret, and is no part of a repository.
    #[error("a repository holds no `@`, `?` or `#`")]
    Reserved,
    /// The suffix `.git` of a URL is dropped once, so a name that still ends in it would read back as another one.
    #[error("the name of a repository does not end in `.git`")]
    EndsInGit,
}

impl Repository {
    /// The repository that the URL of a remote names.
    ///
    /// It reads URLs for HTTPS, SSH and git, as `https://github.com/cruxy-eu/komrade.git`,
    /// and the scp-like form of SSH, as `git@github.com:cruxy-eu/komrade.git`.
    /// A path or a `file://` URL is a clone on this machine, and names no repository.
    pub fn from_remote_url(url: &str) -> Result<Self, RemoteUrlError> {
        url.parse().map(|url: RemoteUrl| url.repository().clone())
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

    /// The repository at `path` on `host`.
    pub(crate) fn from_parts(host: &str, path: &str) -> Result<Self, RepositoryError> {
        if host.is_empty() {
            return Err(RepositoryError::NoHost);
        }
        if [host, path]
            .iter()
            .any(|part| part.contains(['@', '?', '#']))
        {
            return Err(RepositoryError::Reserved);
        }
        let segments: Vec<&str> = without_suffix(path)
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        let [owner @ .., name] = segments.as_slice() else {
            return Err(RepositoryError::NoOwner);
        };
        // Its name is that of a directory too, and these are other ones.
        if owner.is_empty() || segments.iter().any(|part| matches!(*part, "." | "..")) {
            return Err(RepositoryError::NoOwner);
        }
        if without_suffix(name) != *name {
            return Err(RepositoryError::EndsInGit);
        }
        Ok(Self {
            host: host.to_lowercase(),
            owner: owner.join("/").to_lowercase(),
            name: name.to_lowercase(),
        })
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
            return Err(RepositoryError::HasSpace);
        }
        let (host, path) = text.split_once('/').unwrap_or((text, ""));
        Self::from_parts(host, path)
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
                matches!(Repository::from_remote_url(url), Err(RemoteUrlError::Local)),
                "{url}"
            );
        }
    }

    #[test]
    fn says_what_is_missing() {
        for (text, error) in [
            ("", RepositoryError::Empty),
            ("example.com/widgets", RepositoryError::NoOwner),
            ("example.com/acme/..", RepositoryError::NoOwner),
            ("example.com/../../widgets", RepositoryError::NoOwner),
            ("/acme/widgets", RepositoryError::NoHost),
            ("example.com/acme/my widgets", RepositoryError::HasSpace),
            ("token@example.com/acme/widgets", RepositoryError::Reserved),
        ] {
            assert_eq!(text.parse::<Repository>(), Err(error), "{text}");
        }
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
            Err(RepositoryError::NoOwner)
        ));
    }

    #[test]
    fn whatever_the_url_of_a_remote_names_reads_back() {
        for url in [
            "git@example.com:acme/widgets.git/",
            "git@example.com:acme.git/widgets.github",
            "git@example.com:a/.github.git",
            "ssh://git@[::1]:22/acme//tools/Widgets",
            "https://example.com/ÀCME/ΣΑΣ.git",
        ] {
            let repository = Repository::from_remote_url(url).unwrap();
            assert_eq!(repository.to_string().parse(), Ok(repository), "{url}");
        }
        for url in [
            "git@example.com:a/.git.git",
            "git@example.com:acme/widgets.git.git",
            "https://example.com/acme/widgets.GIT.git/",
        ] {
            let error = RepositoryError::EndsInGit;
            assert_eq!(
                Repository::from_remote_url(url),
                Err(RemoteUrlError::Repository { error }),
                "{url}"
            );
        }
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
