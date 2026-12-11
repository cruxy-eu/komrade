//! Who can be written to: me, a Komrade, a workspace, or one session in a workspace.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::names::{
    FactoryName, FactoryNameError, KomradeName, KomradeNameError, SessionName, SessionNameError,
    WorkspaceName, WorkspaceNameError,
};

/// Who can be written to, and who did something: me, a Komrade, a workspace, or one session in a workspace.
///
/// It names no machine and no path, so it is the same from every machine of the fleet.
///
/// | Form | Text |
/// |---|---|
/// | [`Address::Name`] | `tom`, `yuri` |
/// | [`Address::Workspace`] | `komrade/fix-inbox` |
/// | [`Address::Session`] | `claude@komrade/fix-inbox` |
///
/// Its text is what [`FromStr`] reads and what it is written as, also in its serde form.
/// That is the full form, with its factory: the short form `claude@fix-inbox` is only typed,
/// and whoever takes it fills in the factory before it is kept.
/// A free session has no address.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Address {
    /// A name alone: me, or a Komrade at home.
    /// We are named in one namespace, the fleet directory, which alone says which of the two a name is.
    Name { name: KomradeName },
    /// A workspace, in the factory that is its namespace.
    Workspace {
        factory: FactoryName,
        workspace: WorkspaceName,
    },
    /// One session in a workspace. A Komrade that sits in a workspace is the session under its own name.
    Session {
        session: SessionName,
        factory: FactoryName,
        workspace: WorkspaceName,
    },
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
            Self::Workspace { factory, .. } | Self::Session { factory, .. } => Some(factory),
        }
    }
}

impl FromStr for Address {
    type Err = AddressError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        let workspace_of = |path: &str| -> Result<(FactoryName, WorkspaceName), AddressError> {
            let Some((factory, workspace)) = path.split_once('/') else {
                return Err(AddressError::NoFactory { text: text.into() });
            };
            let factory = FactoryName::new(factory).map_err(|error| AddressError::Factory {
                text: text.into(),
                error,
            })?;
            let workspace =
                WorkspaceName::new(workspace).map_err(|error| AddressError::Workspace {
                    text: text.into(),
                    error,
                })?;
            Ok((factory, workspace))
        };
        if let Some((session, path)) = text.split_once('@') {
            let session = SessionName::new(session).map_err(|error| AddressError::Session {
                text: text.into(),
                error,
            })?;
            let (factory, workspace) = workspace_of(path)?;
            return Ok(Self::Session {
                session,
                factory,
                workspace,
            });
        }
        if text.contains('/') {
            let (factory, workspace) = workspace_of(text)?;
            return Ok(Self::Workspace { factory, workspace });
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

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name { name } => write!(f, "{name}"),
            Self::Workspace { factory, workspace } => write!(f, "{factory}/{workspace}"),
            Self::Session {
                session,
                factory,
                workspace,
            } => write!(f, "{session}@{factory}/{workspace}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn factory(name: &str) -> FactoryName {
        FactoryName::new(name).unwrap()
    }

    fn workspace(name: &str) -> WorkspaceName {
        WorkspaceName::new(name).unwrap()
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
                factory: factory("komrade"),
                workspace: workspace("fix-inbox"),
            }
        );
        assert_eq!(
            "claude@komrade/fix-inbox".parse::<Address>().unwrap(),
            Address::Session {
                session: SessionName::new("claude").unwrap(),
                factory: factory("komrade"),
                workspace: workspace("fix-inbox"),
            }
        );
    }

    #[test]
    fn an_address_is_written_as_it_is_read() {
        for text in ["tom", "komrade/fix-inbox", "claude-2@komrade/fix-inbox"] {
            let address: Address = text.parse().unwrap();
            assert_eq!(address.to_string(), text);
            let json = serde_json::to_string(&address).unwrap();
            assert_eq!(json, format!("\"{text}\""));
            assert_eq!(serde_json::from_str::<Address>(&json).unwrap(), address);
        }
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
            "komrade/fix/inbox".parse::<Address>(),
            Err(AddressError::Workspace { .. })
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
