/// A non-empty issue title. Constructing one validates + trims the input, so an
/// empty or whitespace-only title cannot exist.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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
}
