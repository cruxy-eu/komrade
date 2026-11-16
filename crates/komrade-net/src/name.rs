use crate::{MachineId, NetError};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// What a machine is called here.
///
/// It is typed in commands and is one segment of a URL: it starts with a
/// letter or a digit (`.` and `..` mean something else in a URL), goes on
/// with letters, digits, `-`, `_` and `.`, and is no longer than a host's
/// name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MachineName(String);

impl MachineName {
    /// As long as one label of a host name may be.
    const LONGEST: usize = 63;

    /// The start of an id, and what parts it from the name.
    const ID_PART: usize = 9;

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The name closest to `text`, which is what a machine calls itself
    /// and so can be anything.
    pub fn closest_to(text: &str) -> Self {
        let name: String = text
            .chars()
            .map(|c| if Self::is_char(c) { c } else { '-' })
            .collect();
        let name = name.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        match name.get(..name.len().min(Self::LONGEST)) {
            Some(name) if !name.is_empty() => Self(name.to_string()),
            _ => Self("machine".to_string()),
        }
    }

    /// This name with the start of `id`, for when another machine has it.
    pub fn of(&self, id: MachineId) -> Self {
        let id = id.to_string();
        let name = &self.0[..self.0.len().min(Self::LONGEST - Self::ID_PART)];
        Self(format!("{name}-{}", &id[..Self::ID_PART - 1]))
    }

    fn is_char(c: char) -> bool {
        c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
    }
}

impl TryFrom<String> for MachineName {
    type Error = NetError;

    fn try_from(name: String) -> Result<Self, NetError> {
        let named = name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name.len() <= Self::LONGEST
            && name.chars().all(Self::is_char);
        if named {
            Ok(Self(name))
        } else {
            Err(NetError::InvalidName(name))
        }
    }
}

impl FromStr for MachineName {
    type Err = NetError;

    fn from_str(name: &str) -> Result<Self, NetError> {
        name.to_string().try_into()
    }
}

impl From<MachineName> for String {
    fn from(name: MachineName) -> Self {
        name.0
    }
}

impl fmt::Display for MachineName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<str> for MachineName {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for MachineName {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Identity;

    #[test]
    fn a_name_is_something_to_type() {
        for name in ["", "dev box", "dev/box", ".", "..", "-dev", ".dev", "dév"] {
            let error = name.parse::<MachineName>().unwrap_err();
            assert!(matches!(error, NetError::InvalidName(_)), "{name:?}");
        }
        assert_eq!(
            "dev-box_1.local".parse::<MachineName>().unwrap(),
            "dev-box_1.local"
        );
    }

    #[test]
    fn what_a_machine_calls_itself_is_made_typable() {
        assert_eq!(MachineName::closest_to("Tom's MacBook"), "Tom-s-MacBook");
        assert_eq!(MachineName::closest_to(".local"), "local");
        assert_eq!(MachineName::closest_to(".."), "machine");
        assert_eq!(MachineName::closest_to(""), "machine");
    }

    #[test]
    fn a_name_with_the_start_of_an_id_is_still_a_name() {
        let id = Identity::generate().id();
        let name = "laptop".parse::<MachineName>().unwrap().of(id);

        assert_eq!(name, format!("laptop-{}", &id.to_string()[..8]).as_str());
        assert_eq!(name.as_str().parse::<MachineName>().unwrap(), name);
    }

    #[test]
    fn a_name_is_never_longer_than_a_host_name() {
        let long = "a".repeat(16 * 1024);
        let id = Identity::generate().id();

        assert!(long.parse::<MachineName>().is_err());
        let closest = MachineName::closest_to(&long);
        assert_eq!(closest.as_str().len(), 63);
        assert_eq!(closest.of(id).as_str().len(), 63);
        assert!(closest.of(id).as_str().parse::<MachineName>().is_ok());
    }

    #[test]
    fn a_name_that_is_none_is_not_read_from_a_file() {
        #[derive(Debug, Deserialize)]
        struct Named {
            #[allow(dead_code)]
            name: MachineName,
        }

        assert!(toml::from_str::<Named>("name = \"devbox\"").is_ok());
        assert!(toml::from_str::<Named>("name = \"dev box\"").is_err());
        assert!(toml::from_str::<Named>("name = \"..\"").is_err());
    }
}
