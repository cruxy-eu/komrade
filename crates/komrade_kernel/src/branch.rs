//! What a branch is called.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A branch of a repository, as `feature/review/104-control`, by the rules of `git check-ref-format --branch`.
/// With `serde` it is that text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BranchName(String);

/// What can be wrong with a [`BranchName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BranchNameError {
    #[error("a branch name is not empty")]
    Empty,
    #[error("a branch name has no space: `{name}`")]
    HasSpace { name: String },
    #[error("git takes no branch name that {rule}: `{name}`")]
    NotForGit { name: String, rule: &'static str },
}

impl BranchName {
    pub fn new(name: &str) -> Result<Self, BranchNameError> {
        if name.is_empty() {
            return Err(BranchNameError::Empty);
        }
        if name.chars().any(char::is_whitespace) {
            return Err(BranchNameError::HasSpace { name: name.into() });
        }
        if let Some(rule) = broken_rule(name) {
            let name = name.into();
            return Err(BranchNameError::NotForGit { name, rule });
        }
        Ok(Self(name.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What git has against a branch called `name`.
fn broken_rule(name: &str) -> Option<&'static str> {
    let is_forbidden = |c: char| c.is_control() && c.is_ascii() || "~^:?*[\\".contains(c);
    let any_part = |is_so: fn(&str) -> bool| name.split('/').any(is_so);
    [
        (["HEAD", "@"].contains(&name), "means HEAD"),
        (name.starts_with('-'), "begins with `-`"),
        (
            name.contains(is_forbidden),
            "has a control character or one of `~^:?*[\\`",
        ),
        (name.contains(".."), "has `..`"),
        (name.contains("@{"), "has `@{`"),
        (name.ends_with('.'), "ends with `.`"),
        (any_part(str::is_empty), "has nothing before or after a `/`"),
        (
            any_part(|part| part.starts_with('.')),
            "has a part that begins with `.`",
        ),
        (
            any_part(|part| part.ends_with(".lock")),
            "has a part that ends with `.lock`",
        ),
    ]
    .into_iter()
    .find_map(|(is_broken, rule)| is_broken.then_some(rule))
}

impl FromStr for BranchName {
    type Err = BranchNameError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::new(name)
    }
}

impl TryFrom<String> for BranchName {
    type Error = BranchNameError;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        name.parse()
    }
}

impl From<BranchName> for String {
    fn from(name: BranchName) -> Self {
        name.0
    }
}

impl fmt::Display for BranchName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_that_git_takes() {
        for name in [
            "main",
            "fix/a-b.c_d",
            "feature/@home",
            "a@b",
            "head",
            "x.locked",
            "é",
        ] {
            assert_eq!(
                BranchName::new(name).as_ref().map(BranchName::as_str),
                Ok(name)
            );
        }
    }

    #[test]
    fn a_name_that_git_refuses_is_refused() {
        for name in [
            "-lead", "a..b", "x.lock", "x.lock/y", "HEAD", "@", "a@{1}", "a.", ".a", "a/.b", "/a",
            "a/", "a//b", "a~1", "a^", "a:b", "a?", "a*", "a[b", "a\\b", "a\u{7f}", "a\u{1}b",
        ] {
            let refused = BranchName::new(name);
            assert!(
                matches!(refused, Err(BranchNameError::NotForGit { .. })),
                "{name}"
            );
        }
    }
}
