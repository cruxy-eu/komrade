use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// What a machine is called in my fleet, as `laptop` or `devbox`: the name whoever added it chose.
///
/// Every district names a machine by it.
/// It is typed in commands and is one segment of a URL: it starts with a letter or a digit,
/// goes on with letters, digits, `-`, `_` and `.`, and is no longer than a label of a host name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MachineName(String);

/// What can be wrong with a [`MachineName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MachineNameError {
    #[error("a machine name is not empty")]
    Empty,
    #[error("a machine name is at most {longest} characters: `{name}`", longest = MachineName::LONGEST)]
    TooLong { name: String },
    #[error(
        "a machine name starts with a letter or a digit, and goes on with letters, digits, `-`, `_` and `.`: `{name}`"
    )]
    Invalid { name: String },
}

impl MachineName {
    /// As long as one label of a host name may be.
    pub const LONGEST: usize = 63;

    pub fn new(name: &str) -> Result<Self, MachineNameError> {
        let Some(first) = name.chars().next() else {
            return Err(MachineNameError::Empty);
        };
        if name.len() > Self::LONGEST {
            return Err(MachineNameError::TooLong { name: name.into() });
        }
        let valid = first.is_ascii_alphanumeric()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if !valid {
            return Err(MachineNameError::Invalid { name: name.into() });
        }
        Ok(Self(name.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for MachineName {
    type Err = MachineNameError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::new(name)
    }
}

impl TryFrom<String> for MachineName {
    type Error = MachineNameError;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::new(&name)
    }
}

impl From<MachineName> for String {
    fn from(name: MachineName) -> Self {
        name.0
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

impl fmt::Display for MachineName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_something_to_type() {
        for name in ["", "dev box", "dev/box", ".", "..", "-dev", ".dev", "dév"] {
            assert!(name.parse::<MachineName>().is_err(), "{name:?}");
        }
        assert_eq!(
            "dev-box_1.local".parse::<MachineName>().unwrap(),
            "dev-box_1.local"
        );
    }

    #[test]
    fn a_name_that_is_none_is_not_read() {
        for json in ["\"dev box\"", "\"..\""] {
            assert!(serde_json::from_str::<MachineName>(json).is_err(), "{json}");
        }
    }

    #[test]
    fn a_machine_name_is_one_segment_of_a_url() {
        assert_eq!(MachineName::new("devbox-2").unwrap().as_str(), "devbox-2");
        assert_eq!(MachineName::new(""), Err(MachineNameError::Empty));
        assert!(matches!(
            MachineName::new(".hidden"),
            Err(MachineNameError::Invalid { .. })
        ));
        assert!(matches!(
            MachineName::new("dev/box"),
            Err(MachineNameError::Invalid { .. })
        ));
        assert!(matches!(
            MachineName::new(&"a".repeat(MachineName::LONGEST + 1)),
            Err(MachineNameError::TooLong { .. })
        ));
    }

    #[test]
    fn serializes_as_its_name() {
        let name = MachineName::new("laptop").unwrap();
        let json = serde_json::to_string(&name).unwrap();
        assert_eq!(json, "\"laptop\"");
        assert_eq!(serde_json::from_str::<MachineName>(&json).unwrap(), name);
        assert!(serde_json::from_str::<MachineName>("\"no name\"").is_err());
    }
}
