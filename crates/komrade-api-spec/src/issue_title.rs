use serde::{Deserialize, Serialize};

/// A non-empty issue title on the wire. Constructing one validates + trims the
/// input, so clients can validate before sending.
///
/// Mirrors the domain type in `komrade-issue`; the spec never shares domain types.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct IssueTitle(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IssueTitleError {
    #[error("title cannot be empty")]
    Empty,
}

impl IssueTitle {
    /// Validate and normalize a title: trims surrounding whitespace and rejects
    /// an empty result.
    pub fn new(value: impl Into<String>) -> Result<Self, IssueTitleError> {
        let trimmed = value.into().trim().to_string();
        if trimmed.is_empty() {
            return Err(IssueTitleError::Empty);
        }
        Ok(Self(trimmed))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for IssueTitle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for IssueTitle {
    type Error = IssueTitleError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<IssueTitle> for String {
    fn from(t: IssueTitle) -> String {
        t.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_and_accepts_nonempty() {
        let t = IssueTitle::new("  hi  ").unwrap();
        assert_eq!(t.as_str(), "hi");
    }

    #[test]
    fn rejects_empty_string() {
        assert_eq!(IssueTitle::new(""), Err(IssueTitleError::Empty));
    }

    #[test]
    fn rejects_whitespace_only() {
        assert_eq!(IssueTitle::new("   "), Err(IssueTitleError::Empty));
    }

    #[test]
    fn serializes_as_bare_string() {
        let t = IssueTitle::new("hi").unwrap();
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(json, "\"hi\"");
    }

    #[test]
    fn deserializes_nonempty() {
        let t: IssueTitle = serde_json::from_str("\"hi\"").unwrap();
        assert_eq!(t.as_str(), "hi");
    }

    #[test]
    fn deserializing_empty_fails() {
        let result: Result<IssueTitle, _> = serde_json::from_str("\"\"");
        assert!(result.is_err());
    }
}
