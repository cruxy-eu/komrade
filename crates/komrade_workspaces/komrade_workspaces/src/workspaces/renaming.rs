//! Giving a workspace another title. Its name, its address and its directory stay.

use komrade_kernel::{ProjectName, WorkspaceAddress};

use super::starting::LONGEST_TITLE;
use super::{Answer, Kept, Output, RequestId, Step, Workspaces};
use crate::contracts::WorkspaceStoreError;
use crate::workspace::Workspace;

/// Why a workspace has the title that it had.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenameWorkspaceError {
    #[error("there is no workspace `{workspace}`")]
    NoWorkspace { workspace: WorkspaceAddress },
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {error}")]
    Unavailable {
        project: ProjectName,
        error: WorkspaceStoreError,
    },
    #[error("the record of the workspace `{workspace}` cannot be read: {reason}")]
    Unreadable {
        workspace: WorkspaceAddress,
        reason: String,
    },
    #[error("a title says something")]
    NoTitle,
    #[error("a title has {longest} characters at most, and this one has {length}")]
    TitleTooLong { length: usize, longest: usize },
    #[error("a title has no control character: {title:?}")]
    ControlCharacter { title: String },
    #[error("the title of the workspace `{workspace}` was not kept: {error}")]
    NotKept {
        workspace: WorkspaceAddress,
        error: WorkspaceStoreError,
    },
}

impl Workspaces {
    pub(super) fn rename(
        &mut self,
        id: RequestId,
        address: &WorkspaceAddress,
        title: &str,
    ) -> Output {
        match self.renamed(address, title) {
            Ok(workspace) => {
                let output = Output::Save {
                    id,
                    workspace: workspace.clone(),
                };
                self.wait(id, Step::Renaming(workspace), output)
            }
            Err(error) => answer(id, Err(error)),
        }
    }

    /// The workspace at `address` as it is when it is called `title`.
    fn renamed(
        &self,
        address: &WorkspaceAddress,
        title: &str,
    ) -> Result<Workspace, RenameWorkspaceError> {
        let unknown = || RenameWorkspaceError::NoWorkspace {
            workspace: address.clone(),
        };
        let project = self.projects.get(&address.project).ok_or_else(unknown)?;
        let (workspaces, unreadable) = match &project.kept {
            Kept::Loading => {
                return Err(RenameWorkspaceError::NotLoaded {
                    project: address.project.clone(),
                });
            }
            Kept::Unavailable { error } => {
                return Err(RenameWorkspaceError::Unavailable {
                    project: address.project.clone(),
                    error: error.clone(),
                });
            }
            Kept::Loaded {
                workspaces,
                unreadable,
                ..
            } => (workspaces, unreadable),
        };
        if let Some(unreadable) = unreadable.get(address) {
            return Err(RenameWorkspaceError::Unreadable {
                workspace: address.clone(),
                reason: unreadable.reason.clone(),
            });
        }
        let workspace = workspaces.get(address).ok_or_else(unknown)?;
        let mut renamed = workspace.clone();
        renamed.rename(checked(title)?);
        Ok(renamed)
    }

    /// Answers a rename, once it was kept or was not.
    pub(super) fn rename_kept(
        &mut self,
        id: RequestId,
        workspace: Workspace,
        saved: Result<(), WorkspaceStoreError>,
    ) -> Output {
        let renamed = match saved {
            // It may have gone with its project meanwhile.
            Ok(()) if self.kept(&workspace.parts().address).is_none() => {
                Err(RenameWorkspaceError::NoWorkspace {
                    workspace: workspace.into_parts().address,
                })
            }
            Ok(()) => {
                self.keep(&workspace);
                Ok(workspace)
            }
            Err(error) => Err(RenameWorkspaceError::NotKept {
                workspace: workspace.into_parts().address,
                error,
            }),
        };
        answer(id, renamed)
    }
}

/// `title` on one line. One that is too long is refused and not cut, because I typed it.
fn checked(title: &str) -> Result<String, RenameWorkspaceError> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let length = title.chars().count();
    if title.is_empty() {
        Err(RenameWorkspaceError::NoTitle)
    } else if title.contains(char::is_control) {
        // A terminal that lists it would carry it out.
        Err(RenameWorkspaceError::ControlCharacter { title })
    } else if length > LONGEST_TITLE {
        Err(RenameWorkspaceError::TitleTooLong {
            length,
            longest: LONGEST_TITLE,
        })
    } else {
        Ok(title)
    }
}

fn answer(id: RequestId, renamed: Result<Workspace, RenameWorkspaceError>) -> Output {
    Output::Answer {
        id,
        answer: Answer::Renamed(renamed),
    }
}
