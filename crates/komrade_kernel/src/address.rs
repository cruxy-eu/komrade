//! Who can be written to: me, a Komrade, a workspace, or one session in a workspace.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::names::{
    FactoryName, FactoryNameError, FolderName, FolderNameError, KomradeName, KomradeNameError,
    SessionName, SessionNameError, WorkspaceName, WorkspaceNameError,
};

/// Who can be written to, and who did something: me, a Komrade, a workspace, or one session in a workspace.
///
/// It names no machine and no path, so it is the same from every machine of the fleet.
///
/// | Form | Text |
/// |---|---|
/// | [`Address::Name`] | `tom`, `yuri` |
/// | [`Address::Workspace`] | `komrade/fix-inbox`, `kp/0.19/main` |
/// | [`Address::Session`] | `claude@komrade/fix-inbox`, `claude@kp/0.19/main` |
///
/// Its text is what [`FromStr`] reads and what it is written as, also in its serde form.
/// That is the full form, with its factory: the short form `claude@fix-inbox` is only typed,
/// and whoever takes it fills in the factory and the folders before it is kept.
/// A free session has no address.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Address {
    /// A name alone: me, or a Komrade at home.
    /// We are named in one namespace, the fleet directory, which alone says which of the two a name is.
    Name { name: KomradeName },
    /// A workspace.
    Workspace { workspace: WorkspaceAddress },
    /// One session in a workspace. A Komrade that sits in a workspace is the session under its own name.
    Session {
        session: SessionName,
        workspace: WorkspaceAddress,
    },
}

/// The address of a workspace, which is its identity: its factory, the folders it is in, the outermost first, and
/// its name, unique in the last of them. `komrade/fix-inbox` is in no folder, and `kp/0.19/main` in `0.19`.
///
/// Its text is the one it has as an [`Address`], also in its serde form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WorkspaceAddress {
    pub factory: FactoryName,
    pub folders: Vec<FolderName>,
    pub name: WorkspaceName,
}

/// What can be wrong with the text of an [`Address`]: which part, and what is wrong with it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("an address is not empty")]
    Empty,
    #[error("the address `{text}`: {error}")]
    Name {
        text: String,
        error: KomradeNameError,
    },
    #[error("the session of `{text}`: {error}")]
    Session {
        text: String,
        error: SessionNameError,
    },
    #[error("the factory of `{text}`: {error}")]
    Factory {
        text: String,
        error: FactoryNameError,
    },
    #[error("a folder of `{text}`: {error}")]
    Folder {
        text: String,
        error: FolderNameError,
    },
    #[error("the workspace of `{text}`: {error}")]
    Workspace {
        text: String,
        error: WorkspaceNameError,
    },
    /// The short form of a session, which is only typed: whoever takes it fills in the factory.
    #[error(
        "`{text}` names no factory: an address is written with it, as `claude@komrade/fix-inbox`"
    )]
    NoFactory { text: String },
}

impl Address {
    /// The factory that the address is in: none for me and for a Komrade at home.
    pub fn factory(&self) -> Option<&FactoryName> {
        match self {
            Self::Name { .. } => None,
            Self::Workspace { workspace } | Self::Session { workspace, .. } => {
                Some(&workspace.factory)
            }
        }
    }
}

/// The workspace at `path`, which is `text` or the part of it after the `@`.
fn workspace_at(path: &str, text: &str) -> Result<WorkspaceAddress, AddressError> {
    let Some((above, name)) = path.rsplit_once('/') else {
        return Err(AddressError::NoFactory { text: text.into() });
    };
    let mut above = above.split('/');
    let factory = above.next().unwrap_or_default();
    Ok(WorkspaceAddress {
        factory: FactoryName::new(factory).map_err(|error| AddressError::Factory {
            text: text.into(),
            error,
        })?,
        folders: above
            .map(FolderName::new)
            .collect::<Result<_, _>>()
            .map_err(|error| AddressError::Folder {
                text: text.into(),
                error,
            })?,
        name: WorkspaceName::new(name).map_err(|error| AddressError::Workspace {
            text: text.into(),
            error,
        })?,
    })
}

impl FromStr for Address {
    type Err = AddressError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        if let Some((session, path)) = text.split_once('@') {
            let session = SessionName::new(session).map_err(|error| AddressError::Session {
                text: text.into(),
                error,
            })?;
            let workspace = workspace_at(path, text)?;
            return Ok(Self::Session { session, workspace });
        }
        if text.contains('/') {
            let workspace = workspace_at(text, text)?;
            return Ok(Self::Workspace { workspace });
        }
        let name = KomradeName::new(text).map_err(|error| AddressError::Name {
            text: text.into(),
            error,
        })?;
        Ok(Self::Name { name })
    }
}

impl TryFrom<String> for Address {
    type Error = AddressError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Address> for String {
    fn from(address: Address) -> Self {
        address.to_string()
    }
}

impl FromStr for WorkspaceAddress {
    type Err = AddressError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        workspace_at(text, text)
    }
}

impl TryFrom<String> for WorkspaceAddress {
    type Error = AddressError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<WorkspaceAddress> for String {
    fn from(address: WorkspaceAddress) -> Self {
        address.to_string()
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name { name } => write!(f, "{name}"),
            Self::Workspace { workspace } => write!(f, "{workspace}"),
            Self::Session { session, workspace } => write!(f, "{session}@{workspace}"),
        }
    }
}

impl fmt::Display for WorkspaceAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/", self.factory)?;
        for folder in &self.folders {
            write!(f, "{folder}/")?;
        }
        write!(f, "{}", self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn factory(name: &str) -> FactoryName {
        FactoryName::new(name).unwrap()
    }

    fn workspace(called: &str, folders: &[&str], name: &str) -> WorkspaceAddress {
        WorkspaceAddress {
            factory: factory(called),
            folders: folders
                .iter()
                .map(|folder| FolderName::new(folder).unwrap())
                .collect(),
            name: WorkspaceName::new(name).unwrap(),
        }
    }

    #[test]
    fn an_address_is_a_name_a_workspace_or_a_session_in_one() {
        assert_eq!(
            "yuri".parse::<Address>().unwrap(),
            Address::Name {
                name: KomradeName::new("yuri").unwrap()
            }
        );
        assert_eq!(
            "komrade/fix-inbox".parse::<Address>().unwrap(),
            Address::Workspace {
                workspace: workspace("komrade", &[], "fix-inbox"),
            }
        );
        assert_eq!(
            "claude@komrade/fix-inbox".parse::<Address>().unwrap(),
            Address::Session {
                session: SessionName::new("claude").unwrap(),
                workspace: workspace("komrade", &[], "fix-inbox"),
            }
        );
    }

    #[test]
    fn what_stands_between_the_factory_and_the_last_name_is_folders() {
        assert_eq!(
            "kp/0.19/main".parse::<Address>().unwrap(),
            Address::Workspace {
                workspace: workspace("kp", &["0.19"], "main")
            }
        );
        assert_eq!(
            "claude@kp/releases/0.19/main".parse::<Address>().unwrap(),
            Address::Session {
                session: SessionName::new("claude").unwrap(),
                workspace: workspace("kp", &["releases", "0.19"], "main"),
            }
        );
    }

    #[test]
    fn an_address_is_written_as_it_is_read() {
        for text in [
            "tom",
            "komrade/fix-inbox",
            "claude-2@komrade/fix-inbox",
            "kp/0.19/main",
            "claude@kp/releases/0.19/main",
        ] {
            let address: Address = text.parse().unwrap();
            assert_eq!(address.to_string(), text);
            let json = serde_json::to_string(&address).unwrap();
            assert_eq!(json, format!("\"{text}\""));
            assert_eq!(serde_json::from_str::<Address>(&json).unwrap(), address);
        }
    }

    #[test]
    fn the_address_of_a_workspace_is_read_alone() {
        let main = workspace("kp", &["0.19"], "main");

        assert_eq!("kp/0.19/main".parse(), Ok(main.clone()));
        let json = serde_json::to_string(&main).unwrap();
        assert_eq!(json, "\"kp/0.19/main\"");
        assert_eq!(
            serde_json::from_str::<WorkspaceAddress>(&json).unwrap(),
            main
        );
        assert_eq!("".parse::<WorkspaceAddress>(), Err(AddressError::Empty));
        assert_eq!(
            "yuri".parse::<WorkspaceAddress>(),
            Err(AddressError::NoFactory {
                text: "yuri".into()
            })
        );
        assert!(matches!(
            "claude@kp/0.19/main".parse::<WorkspaceAddress>(),
            Err(AddressError::Factory { .. })
        ));
    }

    #[test]
    fn the_short_form_is_not_an_address_that_is_kept() {
        for text in ["claude@fix-inbox", "claude@."] {
            assert_eq!(
                text.parse::<Address>(),
                Err(AddressError::NoFactory { text: text.into() })
            );
        }
    }

    #[test]
    fn an_address_says_which_part_is_wrong() {
        assert_eq!("".parse::<Address>(), Err(AddressError::Empty));
        assert_eq!(
            "claude@komrade/"
                .parse::<Address>()
                .unwrap_err()
                .to_string(),
            "the workspace of `claude@komrade/`: a workspace name is not empty"
        );
        assert_eq!(
            "@komrade/fix-inbox".parse::<Address>(),
            Err(AddressError::Session {
                text: "@komrade/fix-inbox".into(),
                error: SessionNameError::Empty,
            })
        );
        assert!(matches!(
            "Komrade/fix-inbox".parse::<Address>(),
            Err(AddressError::Factory { .. })
        ));
        assert!(matches!(
            "kp/0.19/0.20".parse::<Address>(),
            Err(AddressError::Workspace { .. })
        ));
        assert!(matches!(
            "kp//main".parse::<Address>(),
            Err(AddressError::Folder { .. })
        ));
        assert!(matches!(
            "kp/../main".parse::<Address>(),
            Err(AddressError::Folder { .. })
        ));
        assert!(matches!(
            "a@b@komrade/x".parse::<Address>(),
            Err(AddressError::Factory { .. })
        ));
        assert!(matches!(
            "Tom".parse::<Address>(),
            Err(AddressError::Name { .. })
        ));
        assert!(serde_json::from_str::<Address>("\"claude@fix-inbox\"").is_err());
    }

    #[test]
    fn the_factory_of_an_address() {
        let session: Address = "claude@komrade/fix-inbox".parse().unwrap();
        assert_eq!(session.factory(), Some(&factory("komrade")));
        assert_eq!("yuri".parse::<Address>().unwrap().factory(), None);
    }
}
