//! Who started a session.

use std::fmt;

/// Who started a session, as an opaque key that only its owner reads: `issue/42` for the orchestrator.
/// Starting again with the same owner gives the session it started.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Owner(String);

impl Owner {
    pub fn new(owner: impl Into<String>) -> Self {
        Self(owner.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Owner {
    fn from(owner: &str) -> Self {
        Self::new(owner)
    }
}

impl From<String> for Owner {
    fn from(owner: String) -> Self {
        Self(owner)
    }
}

impl From<Owner> for String {
    fn from(owner: Owner) -> Self {
        owner.0
    }
}

impl fmt::Display for Owner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
