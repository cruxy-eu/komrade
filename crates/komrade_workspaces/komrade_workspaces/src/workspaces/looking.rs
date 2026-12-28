//! Whether a workspace is there, for what is kept next to its record.

use komrade_kernel::{ProjectName, WorkspaceAddress};

use super::{Kept, Workspaces};
use crate::contracts::WorkspaceStoreError;

/// Why nothing is known of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoSuchWorkspace {
    #[error("there is no workspace `{workspace}`")]
    Unknown { workspace: WorkspaceAddress },
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {error}")]
    Unavailable {
        project: ProjectName,
        error: WorkspaceStoreError,
    },
}

impl Workspaces {
    /// Whether a workspace is kept at `address`, also one that was archived or whose record cannot be read. What a disk
    /// or a search says of it changes nothing here.
    ///
    /// # Errors
    ///
    /// [`NoSuchWorkspace`] when none is, or that is not known.
    pub fn check_kept(&self, address: &WorkspaceAddress) -> Result<(), NoSuchWorkspace> {
        let unknown = || NoSuchWorkspace::Unknown {
            workspace: address.clone(),
        };
        let project = self.projects.get(&address.project).ok_or_else(unknown)?;
        match &project.kept {
            Kept::Loading => Err(NoSuchWorkspace::NotLoaded {
                project: address.project.clone(),
            }),
            Kept::Unavailable { error } => Err(NoSuchWorkspace::Unavailable {
                project: address.project.clone(),
                error: error.clone(),
            }),
            Kept::Loaded {
                workspaces,
                unreadable,
                ..
            } => match workspaces.contains_key(address) || unreadable.contains_key(address) {
                true => Ok(()),
                false => Err(unknown()),
            },
        }
    }
}
