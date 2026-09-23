use serde::{Deserialize, Serialize};

/// An issue's number on the wire (e.g. `#42`).
///
/// Mirrors the domain type in `komrade-issue`; the spec never shares domain types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IssueNumber(u64);

impl IssueNumber {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn value(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for IssueNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<u64> for IssueNumber {
    fn from(value: u64) -> Self {
        Self(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_as_a_bare_number() {
        let id = IssueNumber::from(42);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "42");
        let back: IssueNumber = serde_json::from_str(&json).unwrap();
        assert_eq!(back, id);
    }
}
