//! Who can be written to: me, a Komrade, a workspace, or one session in a workspace.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::names::{
    FolderName, FolderNameError, KomradeName, KomradeNameError, ProjectName, ProjectNameError,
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
/// That is the full form, with its project: the short form `claude@fix-inbox` is only typed,
/// and whoever takes it fills in the project and the folders before it is kept.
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

/// The address of a workspace, which is its identity: its project, the folders it is in, the outermost first, and
/// its name, unique in the last of them. `komrade/fix-inbox` is in no folder, and `kp/0.19/main` in `0.19`.
///
/// Its text is the one it has as an [`Address`], also in its serde form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WorkspaceAddress {
    pub project: ProjectName,
    pub folders: Vec<FolderName>,
    pub name: WorkspaceName,
}

/// The address of one session in a workspace: `claude@komrade/fix-inbox`. It is for whoever can only mean a session.
///
/// Its text is the one it has as an [`Address`], also in its serde form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SessionAddress {
    pub session: SessionName,
    pub workspace: WorkspaceAddress,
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
    #[error("the project of `{text}`: {error}")]
    Project {
        text: String,
        error: ProjectNameError,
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
    /// The short form of a session, which is only typed: whoever takes it fills in the project.
    #[error(
        "`{text}` names no project: an address is written with it, as `claude@komrade/fix-inbox`"
    )]
    NoProject { text: String },
    #[error(
        "`{text}` names no session: the address of one is written as `claude@komrade/fix-inbox`"
    )]
    NoSession { text: String },
}

impl Address {
    /// The project that the address is in: none for me and for a Komrade at home.
    pub fn project(&self) -> Option<&ProjectName> {
        match self {
            Self::Name { .. } => None,
            Self::Workspace { workspace } | Self::Session { workspace, .. } => {
                Some(&workspace.project)
            }
        }
    }
}

/// The workspace at `path`, which is `text` or the part of it after the `@`.
fn workspace_at(path: &str, text: &str) -> Result<WorkspaceAddress, AddressError> {
    let Some((above, name)) = path.rsplit_once('/') else {
        return Err(AddressError::NoProject { text: text.into() });
    };
    let mut above = above.split('/');
    let project = above.next().unwrap_or_default();
    Ok(WorkspaceAddress {
        project: ProjectName::new(project).map_err(|error| AddressError::Project {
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
        if text.contains('@') {
            return text.parse::<SessionAddress>().map(Self::from);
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

impl FromStr for SessionAddress {
    type Err = AddressError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        let Some((session, path)) = text.split_once('@') else {
            return Err(AddressError::NoSession { text: text.into() });
        };
        let session = SessionName::new(session).map_err(|error| AddressError::Session {
            text: text.into(),
            error,
        })?;
        let workspace = workspace_at(path, text)?;
        Ok(Self { session, workspace })
    }
}

impl TryFrom<String> for SessionAddress {
    type Error = AddressError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<SessionAddress> for String {
    fn from(address: SessionAddress) -> Self {
        address.to_string()
    }
}

impl From<SessionAddress> for Address {
    fn from(SessionAddress { session, workspace }: SessionAddress) -> Self {
        Self::Session { session, workspace }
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

impl fmt::Display for SessionAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.session, self.workspace)
    }
}

impl fmt::Display for WorkspaceAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/", self.project)?;
        for folder in &self.folders {
            write!(f, "{folder}/")?;
        }
        write!(f, "{}", self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str) -> ProjectName {
        ProjectName::new(name).unwrap()
    }

    fn workspace(called: &str, folders: &[&str], name: &str) -> WorkspaceAddress {
        WorkspaceAddress {
            project: project(called),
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
    fn what_stands_between_the_project_and_the_last_name_is_folders() {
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
    fn a_number_is_the_workspace_when_it_is_last_and_a_folder_before_that() {
        for (text, read) in [
            ("platform/104", workspace("platform", &[], "104")),
            ("platform/104/main", workspace("platform", &["104"], "main")),
            ("platform/104/104", workspace("platform", &["104"], "104")),
        ] {
            assert_eq!(text.parse::<WorkspaceAddress>().unwrap(), read);
            assert_eq!(read.to_string(), text);
            assert_eq!(
                format!("claude@{text}").parse::<Address>().unwrap(),
                Address::Session {
                    session: SessionName::new("claude").unwrap(),
                    workspace: read,
                }
            );
        }
        assert!(
            "platform/0.19".parse::<WorkspaceAddress>().is_err(),
            "a folder alone is no address"
        );
        assert!("104".parse::<Address>().is_err(), "nobody is a number");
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
    fn the_address_of_a_session_is_read_alone_and_nothing_else_is_one() {
        let text = "claude@kp/0.19/main";
        let claude = SessionAddress {
            session: SessionName::new("claude").unwrap(),
            workspace: workspace("kp", &["0.19"], "main"),
        };

        assert_eq!(text.parse(), Ok(claude.clone()));
        assert_eq!(claude.to_string(), text);
        let json = serde_json::to_string(&claude).unwrap();
        assert_eq!(json, format!("\"{text}\""));
        assert_eq!(
            serde_json::from_str::<SessionAddress>(&json).unwrap(),
            claude
        );
        assert_eq!(Address::from(claude), text.parse().unwrap());
        assert_eq!("".parse::<SessionAddress>(), Err(AddressError::Empty));
        for text in ["tom", "kp/0.19/main"] {
            let refused = text.parse::<SessionAddress>();
            assert_eq!(refused, Err(AddressError::NoSession { text: text.into() }));
            assert!(serde_json::from_str::<SessionAddress>(&format!("\"{text}\"")).is_err());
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
            Err(AddressError::NoProject {
                text: "yuri".into()
            })
        );
        assert!(matches!(
            "claude@kp/0.19/main".parse::<WorkspaceAddress>(),
            Err(AddressError::Project { .. })
        ));
    }

    #[test]
    fn the_short_form_is_not_an_address_that_is_kept() {
        for text in ["claude@fix-inbox", "claude@."] {
            assert_eq!(
                text.parse::<Address>(),
                Err(AddressError::NoProject { text: text.into() })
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
            Err(AddressError::Project { .. })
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
            Err(AddressError::Project { .. })
        ));
        assert!(matches!(
            "Tom".parse::<Address>(),
            Err(AddressError::Name { .. })
        ));
        assert!(serde_json::from_str::<Address>("\"claude@fix-inbox\"").is_err());
    }

    #[test]
    fn the_project_of_an_address() {
        let session: Address = "claude@komrade/fix-inbox".parse().unwrap();
        assert_eq!(session.project(), Some(&project("komrade")));
        assert_eq!("yuri".parse::<Address>().unwrap().project(), None);
    }
}
