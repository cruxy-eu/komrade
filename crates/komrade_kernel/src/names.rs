//! The names that an [address](crate::Address) is built from: of a project, a folder, a workspace, a session and a
//! Komrade. Next to them the name of a factory, which is in no address.
//!
//! Each but a folder's is a name of the grammar of addresses: a lowercase letter, then lowercase letters, digits and `-`,
//! as `komrade`, `fix-inbox`, `claude-2` and `yuri`.
//! So no name holds the `/` and the `@` that join them, nor the `.` and the `:` that tmux takes from the name of a
//! tmux session, and each is one segment of a path and of a URL.
//! A folder is named after its directory, so its name may also start with a digit and hold a `.`: `0.19`.
//! The code of a repository is in no address, and has the same grammar, so that `kp#13` reads one way.
//! Each type says what is wrong in its own words, with an error of its own.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// What a factory is called, as `acme`: unique in the fleet among the factories. No address holds it, so a project may
/// have the same name.
///
/// An alias of a factory is a `FactoryName` too.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FactoryName(String);

/// What can be wrong with a [`FactoryName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FactoryNameError {
    #[error("a factory name is not empty")]
    Empty,
    #[error("a factory name is at most {longest} characters: `{name}`", longest = LONGEST)]
    TooLong { name: String },
    #[error(
        "a factory name starts with a lowercase letter, and goes on with lowercase letters, digits and `-`: `{name}`"
    )]
    Invalid { name: String },
}

/// What a project is called, as `komrade` or `gmq`: unique in the fleet, and the namespace of its workspaces.
///
/// An alias of a project is a `ProjectName` too.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProjectName(String);

/// What can be wrong with a [`ProjectName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectNameError {
    #[error("a project name is not empty")]
    Empty,
    #[error("a project name is at most {longest} characters: `{name}`", longest = LONGEST)]
    TooLong { name: String },
    #[error(
        "a project name starts with a lowercase letter, and goes on with lowercase letters, digits and `-`: `{name}`"
    )]
    Invalid { name: String },
}

/// What a folder of a project is called, as `0.19`: a directory between the project's and a worktree, which groups
/// the workspaces in it and is part of their address.
///
/// It is named after that directory, so it may start with a digit and hold a `.`.
/// It never starts with a `.`, so it is no hidden directory, and never `.` or `..`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FolderName(String);

/// What can be wrong with a [`FolderName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FolderNameError {
    #[error("a folder name is not empty")]
    Empty,
    #[error("a folder name is at most {longest} characters: `{name}`", longest = LONGEST)]
    TooLong { name: String },
    #[error(
        "a folder name starts with a lowercase letter or a digit, and goes on with lowercase letters, digits, `-` and `.`: `{name}`"
    )]
    Invalid { name: String },
}

/// What a workspace is called in its folder of its project, as `fix-inbox`: the hub of its factory hands it out, once.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WorkspaceName(String);

/// What can be wrong with a [`WorkspaceName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceNameError {
    #[error("a workspace name is not empty")]
    Empty,
    #[error("a workspace name is at most {longest} characters: `{name}`", longest = LONGEST)]
    TooLong { name: String },
    #[error(
        "a workspace name starts with a lowercase letter or a digit, and goes on with lowercase letters, digits and `-`: `{name}`"
    )]
    Invalid { name: String },
}

/// What a session is called in its place, as `claude`, `claude-2` or `terminal`:
/// unique in its workspace, in the home of its Komrade, or on its machine for a free session.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SessionName(String);

/// What can be wrong with a [`SessionName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SessionNameError {
    #[error("a session name is not empty")]
    Empty,
    #[error("a session name is at most {longest} characters: `{name}`", longest = LONGEST)]
    TooLong { name: String },
    #[error(
        "a session name starts with a lowercase letter, and goes on with lowercase letters, digits and `-`: `{name}`"
    )]
    Invalid { name: String },
}

/// What a Komrade is called, as `yuri`: unique in the fleet, and no project's.
///
/// I am named in the same namespace, the fleet directory, so a Komrade cannot take my name,
/// and an [address](crate::Address) of a name alone holds a `KomradeName` for me too.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct KomradeName(String);

/// What can be wrong with a [`KomradeName`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KomradeNameError {
    #[error("a Komrade name is not empty")]
    Empty,
    #[error("a Komrade name is at most {longest} characters: `{name}`", longest = LONGEST)]
    TooLong { name: String },
    #[error(
        "a Komrade name starts with a lowercase letter, and goes on with lowercase letters, digits and `-`: `{name}`"
    )]
    Invalid { name: String },
}

/// The short name of a repository, as `kp` in `kp#13`: unique in the fleet, and declared with a project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RepositoryCode(String);

/// What can be wrong with a [`RepositoryCode`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RepositoryCodeError {
    #[error("the code of a repository is not empty")]
    Empty,
    #[error("the code of a repository is at most {longest} characters: `{name}`", longest = LONGEST_CODE)]
    TooLong { name: String },
    #[error(
        "the code of a repository starts with a lowercase letter, and goes on with lowercase letters, digits and `-`: `{name}`"
    )]
    Invalid { name: String },
}

/// As long as one label of a host name may be, and so as long as any name.
const LONGEST: usize = 63;

/// A code stands before the number of a pull request, in a line that has room for little.
const LONGEST_CODE: usize = 16;

/// What is wrong with a name, before a type says it in its own words.
enum Fault {
    Empty,
    TooLong,
    Invalid,
}

/// Which characters a name is of.
#[derive(Clone, Copy)]
enum Grammar {
    /// A lowercase letter, then lowercase letters, digits and `-`.
    Name,
    /// A lowercase letter or a digit, then those and `-`: a workspace may be called after a number.
    Workspace,
    /// As a workspace, and with `.`.
    Folder,
}

fn check(name: &str, grammar: Grammar, longest: usize) -> Result<(), Fault> {
    let Some(first) = name.chars().next() else {
        return Err(Fault::Empty);
    };
    if name.len() > longest {
        return Err(Fault::TooLong);
    }
    let common = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let valid = match grammar {
        Grammar::Name => first.is_ascii_lowercase() && name.chars().all(common),
        Grammar::Workspace => first != '-' && name.chars().all(common),
        Grammar::Folder => {
            (first.is_ascii_lowercase() || first.is_ascii_digit())
                && name.chars().all(|c| common(c) || c == '.')
        }
    };
    if valid { Ok(()) } else { Err(Fault::Invalid) }
}

/// What every name has besides its check: how it is made, read and written.
macro_rules! name {
    ($name:ident, $error:ident, $grammar:expr, $longest:expr) => {
        impl $name {
            /// As long as a name may be.
            pub const LONGEST: usize = $longest;

            pub fn new(name: &str) -> Result<Self, $error> {
                match check(name, $grammar, $longest) {
                    Ok(()) => Ok(Self(name.into())),
                    Err(Fault::Empty) => Err($error::Empty),
                    Err(Fault::TooLong) => Err($error::TooLong { name: name.into() }),
                    Err(Fault::Invalid) => Err($error::Invalid { name: name.into() }),
                }
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl FromStr for $name {
            type Err = $error;

            fn from_str(name: &str) -> Result<Self, Self::Err> {
                Self::new(name)
            }
        }

        impl TryFrom<String> for $name {
            type Error = $error;

            fn try_from(name: String) -> Result<Self, Self::Error> {
                Self::new(&name)
            }
        }

        impl From<$name> for String {
            fn from(name: $name) -> Self {
                name.0
            }
        }

        impl PartialEq<str> for $name {
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }

        impl PartialEq<&str> for $name {
            fn eq(&self, other: &&str) -> bool {
                self.0 == *other
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

name!(FactoryName, FactoryNameError, Grammar::Name, LONGEST);
name!(ProjectName, ProjectNameError, Grammar::Name, LONGEST);
name!(FolderName, FolderNameError, Grammar::Folder, LONGEST);
name!(
    WorkspaceName,
    WorkspaceNameError,
    Grammar::Workspace,
    LONGEST
);
name!(SessionName, SessionNameError, Grammar::Name, LONGEST);
name!(KomradeName, KomradeNameError, Grammar::Name, LONGEST);
name!(
    RepositoryCode,
    RepositoryCodeError,
    Grammar::Name,
    LONGEST_CODE
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_a_lowercase_letter_then_lowercase_letters_digits_and_hyphens() {
        for name in ["komrade", "fix-inbox", "claude-2", "a", "x1-"] {
            assert_eq!(SessionName::new(name).unwrap(), name);
        }
        for name in [
            "Komrade",
            "2fa",
            "-x",
            "fix_inbox",
            "fix.inbox",
            "a/b",
            "a@b",
            "a:b",
            "fix inbox",
            "ünï",
        ] {
            assert_eq!(
                SessionName::new(name),
                Err(SessionNameError::Invalid { name: name.into() }),
                "{name:?}"
            );
        }
    }

    #[test]
    fn a_workspace_may_start_with_a_digit_and_holds_no_dot() {
        for name in ["9999", "2fa", "fix-inbox"] {
            assert_eq!(WorkspaceName::new(name).unwrap(), name);
        }
        for name in ["0.19", "-9", "Fix", "a/b"] {
            assert_eq!(
                WorkspaceName::new(name),
                Err(WorkspaceNameError::Invalid { name: name.into() }),
                "{name:?}"
            );
        }
    }

    #[test]
    fn a_folder_may_start_with_a_digit_and_hold_a_dot() {
        for name in ["0.19", "releases", "2026-q1", "v1.2.x"] {
            assert_eq!(FolderName::new(name).unwrap(), name);
        }
        for name in [".", "..", ".git", "-x", "V1", "a/b", "a_b", "a:b", "a@b"] {
            assert_eq!(
                FolderName::new(name),
                Err(FolderNameError::Invalid { name: name.into() }),
                "{name:?}"
            );
        }
    }

    #[test]
    fn a_name_is_not_empty_and_not_longer_than_a_label_of_a_host() {
        assert_eq!(ProjectName::new(""), Err(ProjectNameError::Empty));
        assert!(ProjectName::new(&"a".repeat(ProjectName::LONGEST)).is_ok());
        assert_eq!(
            ProjectName::new(&"a".repeat(ProjectName::LONGEST + 1)),
            Err(ProjectNameError::TooLong {
                name: "a".repeat(ProjectName::LONGEST + 1)
            })
        );
    }

    #[test]
    fn each_name_says_what_is_wrong_in_its_own_words() {
        assert_eq!(
            ProjectName::new("").unwrap_err().to_string(),
            "a project name is not empty"
        );
        assert_eq!(
            FactoryName::new("Acme").unwrap_err().to_string(),
            "a factory name starts with a lowercase letter, and goes on with lowercase letters, digits and `-`: `Acme`"
        );
        assert_eq!(
            WorkspaceName::new("Fix").unwrap_err().to_string(),
            "a workspace name starts with a lowercase letter or a digit, and goes on with lowercase letters, digits and `-`: `Fix`"
        );
        assert_eq!(
            SessionName::new(&"s".repeat(64)).unwrap_err().to_string(),
            format!(
                "a session name is at most 63 characters: `{}`",
                "s".repeat(64)
            )
        );
        assert_eq!(
            KomradeName::new("yuri@home").unwrap_err().to_string(),
            "a Komrade name starts with a lowercase letter, and goes on with lowercase letters, digits and `-`: `yuri@home`"
        );
    }

    #[test]
    fn a_code_is_short_and_holds_nothing_that_ends_it_before_a_number() {
        for code in ["k", "kp", "widgets-platform"] {
            assert_eq!(RepositoryCode::new(code).unwrap(), code);
        }
        for code in ["KP", "kp#", "2k", "k p", "k/p"] {
            assert_eq!(
                RepositoryCode::new(code),
                Err(RepositoryCodeError::Invalid { name: code.into() }),
                "{code:?}"
            );
        }
        assert_eq!(RepositoryCode::new(""), Err(RepositoryCodeError::Empty));
        assert_eq!(
            RepositoryCode::new("widgets-platforms")
                .unwrap_err()
                .to_string(),
            "the code of a repository is at most 16 characters: `widgets-platforms`"
        );
    }

    #[test]
    fn a_name_is_read_and_written_as_its_text() {
        let name: SessionName = "claude-2".parse().unwrap();
        assert_eq!(name.to_string(), "claude-2");
        assert_eq!(serde_json::to_string(&name).unwrap(), "\"claude-2\"");
        assert_eq!(
            serde_json::from_str::<SessionName>("\"claude-2\"").unwrap(),
            name
        );
        assert!(serde_json::from_str::<KomradeName>("\"Yuri\"").is_err());
        assert_eq!(String::from(name), "claude-2");
    }
}
