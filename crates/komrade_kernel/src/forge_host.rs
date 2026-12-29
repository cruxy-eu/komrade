//! What names a forge.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::Repository;

/// The host of a forge, as `github.com`: what names a forge.
///
/// Case does not matter, so it is held in lowercase, as the host of a [`Repository`] is.
/// With `serde` it is that text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ForgeHost(String);

/// What can be wrong with a [`ForgeHost`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgeHostError {
    #[error("the host of a forge is not empty")]
    Empty,
    #[error("the host of a forge has no space and no slash: `{host}`")]
    NotAHost { host: String },
}

impl ForgeHost {
    pub fn new(host: &str) -> Result<Self, ForgeHostError> {
        if host.is_empty() {
            return Err(ForgeHostError::Empty);
        }
        if host.chars().any(|part| part.is_whitespace() || part == '/') {
            return Err(ForgeHostError::NotAHost { host: host.into() });
        }
        Ok(Self(host.to_lowercase()))
    }

    /// The host of the forge that a repository is on.
    pub fn of(repository: &Repository) -> Self {
        Self(repository.host().to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ForgeHost {
    type Err = ForgeHostError;

    fn from_str(host: &str) -> Result<Self, Self::Err> {
        Self::new(host)
    }
}

impl TryFrom<String> for ForgeHost {
    type Error = ForgeHostError;

    fn try_from(host: String) -> Result<Self, Self::Error> {
        host.parse()
    }
}

impl From<ForgeHost> for String {
    fn from(host: ForgeHost) -> Self {
        host.0
    }
}

impl fmt::Display for ForgeHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_of_a_forge_is_one_name_in_lower_case() {
        assert_eq!(ForgeHost::new(""), Err(ForgeHostError::Empty));
        assert!(matches!(
            ForgeHost::new("example.com/acme"),
            Err(ForgeHostError::NotAHost { .. })
        ));
        assert!(matches!(
            ForgeHost::new("example com"),
            Err(ForgeHostError::NotAHost { .. })
        ));
        let repository: Repository = "Example.com/acme/widgets".parse().unwrap();
        assert_eq!(
            ForgeHost::new("Example.COM").unwrap(),
            ForgeHost::of(&repository)
        );
        assert_eq!(ForgeHost::of(&repository).as_str(), "example.com");
    }

    #[test]
    fn the_host_of_a_forge_is_its_text_in_json() {
        let host = ForgeHost::new("github.com").unwrap();

        let json = serde_json::to_string(&host).unwrap();

        assert_eq!(json, r#""github.com""#);
        assert_eq!(serde_json::from_str::<ForgeHost>(&json).unwrap(), host);
        assert!(serde_json::from_str::<ForgeHost>(r#""github.com/acme""#).is_err());
    }
}
