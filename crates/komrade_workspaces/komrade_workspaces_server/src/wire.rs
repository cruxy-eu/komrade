//! The workspaces as they travel: each type of `komrade_workspaces` that the feature shows, as the wire's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_workspaces::{self as core, End, Request, WhatToRemove};
use komrade_workspaces_api::{
    self as api, AddRepository, AdoptWorktree, ArchiveWorkspace, CleanBuildDirectories,
    ForgetWorkspace, ListBranches, ProposeWorkspace, RemoveClone, RemoveWorkspace, RemoveWorktree,
    RenameWorkspace, StartWorkspace, WorkspacesOperation,
};

use crate::layouts::ChangeLayout;

/// What a client asks.
pub(crate) enum Asked {
    Of(Box<Request>),
    /// To clean the build directories of the worktree at `path`, which changes no workspace.
    Clean {
        path: PathBuf,
    },
    /// To lay out the panes of a workspace anew, which waits for no other request.
    LayOut(ChangeLayout),
}

/// To start a workspace, whether a client asks or the daemon itself.
pub(crate) fn start(start: StartWorkspace) -> Request {
    let StartWorkspace {
        project,
        folders,
        prompt,
        name,
        branch,
        repositories,
        base,
        parent,
        placement,
    } = start;
    Request::Start(core::StartWorkspace {
        project,
        folders,
        prompt,
        name,
        branch: branch.map(|branch| match branch {
            api::StartOn::New(branch) => core::StartOn::New { branch },
            api::StartOn::Existing(branch) => core::StartOn::Existing { branch },
        }),
        repositories,
        base,
        parent,
        placement: match placement {
            api::Placement::Anywhere => core::Placement::Anywhere,
            api::Placement::Machine(machine) => core::Placement::Machine { machine },
        },
    })
}

pub(crate) fn asked(operation: WorkspacesOperation) -> Asked {
    let request = match operation {
        WorkspacesOperation::CleanBuildDirectories(CleanBuildDirectories { path }) => {
            return Asked::Clean { path };
        }
        WorkspacesOperation::PlaceTab(place) => return Asked::LayOut(ChangeLayout::Place(place)),
        WorkspacesOperation::CloseTab(close) => return Asked::LayOut(ChangeLayout::Close(close)),
        WorkspacesOperation::ShareSplit(share) => return Asked::LayOut(ChangeLayout::Share(share)),
        WorkspacesOperation::RenameWorkspace(RenameWorkspace { workspace, title }) => {
            Request::Rename { workspace, title }
        }
        WorkspacesOperation::ForgetWorkspace(ForgetWorkspace { workspace }) => {
            Request::Forget { workspace }
        }
        WorkspacesOperation::RemoveWorktree(RemoveWorktree {
            path,
            lose_work,
            end_sessions,
        }) => Request::Remove {
            path,
            what: WhatToRemove::Worktree,
            lose_work,
            end: end_sessions,
        },
        WorkspacesOperation::RemoveClone(RemoveClone {
            path,
            lose_work,
            end_sessions,
        }) => Request::Remove {
            path,
            what: WhatToRemove::Clone,
            lose_work,
            end: end_sessions,
        },
        WorkspacesOperation::StartWorkspace(start) => self::start(start),
        WorkspacesOperation::ProposeWorkspace(ProposeWorkspace {
            project,
            folders,
            input,
            name,
            branch,
            repositories,
            base,
            ask,
        }) => Request::Propose(core::ProposeWorkspace {
            project,
            folders,
            input,
            name,
            branch,
            repositories,
            base,
            ask: match ask {
                api::AskForge::Known => core::AskForge::Known,
                api::AskForge::IfOn => core::AskForge::IfOn,
                api::AskForge::Once => core::AskForge::Once,
            },
        }),
        WorkspacesOperation::ListBranches(ListBranches { project, folders }) => {
            Request::ListBranches(core::ListBranches { project, folders })
        }
        WorkspacesOperation::AddRepository(AddRepository {
            workspace,
            repository,
        }) => Request::AddRepository(core::AddRepository {
            workspace,
            repository,
        }),
        WorkspacesOperation::AdoptWorktree(AdoptWorktree { path, name }) => {
            Request::Adopt { path, name }
        }
        WorkspacesOperation::ArchiveWorkspace(ArchiveWorkspace {
            workspace,
            consent,
            caller,
        }) => Request::End {
            workspace,
            how: End::Archive,
            consent: consent_of(consent),
            caller: caller.map(caller_of),
        },
        WorkspacesOperation::RemoveWorkspace(RemoveWorkspace {
            workspace,
            consent,
            caller,
        }) => Request::End {
            workspace,
            how: End::Remove,
            consent: consent_of(consent),
            caller: caller.map(caller_of),
        },
    };
    Asked::Of(Box::new(request))
}

fn caller_of(caller: api::Caller) -> core::Caller {
    core::Caller {
        terminal: caller.terminal,
        lobby: core::Lobby {
            command: caller.lobby.command,
            directory: caller.lobby.directory,
        },
    }
}

fn consent_of(asked: api::Consent) -> core::Consent {
    let api::Consent {
        forget,
        lose_work,
        end_sessions,
    } = asked;
    core::Consent {
        forget,
        lose_work,
        end_sessions,
    }
}

/// The live state.
pub(crate) fn tree(tree: &core::Tree) -> api::Tree {
    api::Tree {
        projects: tree
            .projects
            .iter()
            .map(|project| api::ProjectTree {
                name: project.name.clone(),
                status: match &project.status {
                    core::ProjectStatus::Reading => api::ProjectStatus::Reading,
                    core::ProjectStatus::Ready => api::ProjectStatus::Ready,
                    core::ProjectStatus::Unavailable { error } => api::ProjectStatus::Unavailable {
                        reason: unavailable(error.clone()),
                    },
                },
                contents: contents(&project.contents),
            })
            .collect(),
        outside: tree.outside.iter().filter_map(outside).collect(),
        search: match tree.search {
            core::TreeSearch::First => api::TreeSearch::First,
            core::TreeSearch::Again => api::TreeSearch::Again,
            core::TreeSearch::Done => api::TreeSearch::Done,
        },
    }
}

fn contents(contents: &core::Contents) -> api::Contents {
    api::Contents {
        workspaces: contents.workspaces.iter().map(workspace).collect(),
        discovered: contents
            .discovered
            .iter()
            .filter_map(|discovered| {
                Some(api::Discovered {
                    worktree: worktree(&discovered.worktree)?,
                    proposed: discovered.proposed.clone(),
                })
            })
            .collect(),
        unreadable: contents
            .unreadable
            .iter()
            .map(|it| api::UnreadableWorkspace {
                address: it.address.clone(),
                directory: it.directory.as_deref().map(readable),
                reason: it.reason.clone(),
            })
            .collect(),
        folders: contents
            .folders
            .iter()
            .map(|folder| api::Folder {
                name: folder.name.clone(),
                contents: self::contents(&folder.contents),
            })
            .collect(),
    }
}

pub(crate) fn workspace(listed: &core::ListedWorkspace) -> api::Workspace {
    let kept = &listed.workspace;
    api::Workspace {
        address: kept.parts().address.clone(),
        title: kept.parts().title.as_str().to_owned(),
        prompt: kept.parts().prompt.clone(),
        placement: match &kept.parts().placement {
            core::Placement::Anywhere => api::Placement::Anywhere,
            core::Placement::Machine { machine } => api::Placement::Machine(machine.clone()),
        },
        machine: kept.parts().machine.clone(),
        directory: listed.directory.as_deref().map(readable),
        parent: kept.parts().parent.clone(),
        repositories: kept
            .parts()
            .repositories
            .iter()
            .map(|touched| api::WorkspaceRepository {
                repository: touched.repository.clone(),
                branches: touched.branches.clone(),
                base: touched.base.clone(),
            })
            .collect(),
        can_join: listed.can_join.clone(),
        worktrees: worktrees(&listed.worktrees),
        placed_at: kept.parts().placed_at,
        archived_at: kept.parts().archived_at,
        unfinished: unfinished_work(kept).map(|work| api::Unfinished {
            work,
            reason: listed.not_finished.clone(),
        }),
    }
}

fn unfinished_work(workspace: &core::Workspace) -> Option<api::UnfinishedWork> {
    match workspace.how_it_ends() {
        Some(End::Archive) => Some(api::UnfinishedWork::Archiving),
        Some(End::Remove) => Some(api::UnfinishedWork::Removing),
        None => workspace
            .parts()
            .unfinished
            .as_ref()
            .map(|_| api::UnfinishedWork::Making),
    }
}

fn worktrees(found: &[core::FoundWorktree]) -> Vec<api::Worktree> {
    found.iter().filter_map(worktree).collect()
}

/// None for a path that is no text, as in [`worktree`]. A configured project whose directory has such a path is left
/// out.
fn outside(found: &core::OutsideWorktree) -> Option<api::OutsideWorktree> {
    let project = found.configured_project.as_ref();
    Some(api::OutsideWorktree {
        worktree: worktree(&found.worktree)?,
        configured_project: project
            .filter(|project| project.directory.to_str().is_some())
            .map(|project| api::InConfiguredProject {
                name: project.name.clone(),
                aliases: project.aliases.clone(),
                directory: project.directory.clone(),
            }),
    })
}

/// None for a path that is no text: JSON has no form for it, and one that is changed would name something else.
fn worktree(found: &core::FoundWorktree) -> Option<api::Worktree> {
    found.path.to_str()?;
    Some(api::Worktree {
        path: found.path.clone(),
        kind: match found.kind {
            core::WorktreeKind::Clone => api::WorktreeKind::Clone,
            core::WorktreeKind::Linked
            | core::WorktreeKind::HalfMade
            | core::WorktreeKind::HalfRemoved => api::WorktreeKind::Linked,
        },
        repository: found.repository().cloned(),
        branch: found.branch.clone(),
    })
}

/// Why a project is unavailable.
fn unavailable(error: core::ProjectUnavailable) -> String {
    match error {
        core::ProjectUnavailable::NotKept { error } => error.reason,
        error @ (core::ProjectUnavailable::NotSearched { .. }
        | core::ProjectUnavailable::Emptied { .. }) => error.to_string(),
    }
}

/// Each build directory that was measured. git was asked about each, so its path is text.
pub(crate) fn directories(measured: Vec<core::BuildDirectory>) -> Vec<api::BuildDirectory> {
    let each = measured.into_iter().map(|it| api::BuildDirectory {
        path: it.path,
        bytes: it.bytes,
    });
    each.collect()
}

/// What was read of the files of a worktree.
pub(crate) fn files(read: Result<core::TrackedFiles, core::TrackedFilesError>) -> api::FileList {
    match read {
        Ok(core::TrackedFiles { paths, left_out }) => api::FileList::Listed { paths, left_out },
        Err(core::TrackedFilesError { reason }) => api::FileList::Unavailable { reason },
    }
}

/// `path` for somebody to read, with a mark for what is no text in it.
pub(crate) fn readable(path: &Path) -> PathBuf {
    path.to_string_lossy().into_owned().into()
}

pub(crate) fn proposals(proposals: core::Proposals) -> api::Proposals {
    let core::Proposals { proposals, refused } = proposals;
    api::Proposals {
        proposals: proposals.into_iter().map(proposed).collect(),
        refused: refused.map(|error| Box::new(start_error(*error))),
    }
}

fn proposed(proposal: core::Proposal) -> api::Proposal {
    match proposal {
        core::Proposal::New {
            workspace,
            branch,
            repositories,
            to_clone,
            starts_from,
        } => api::Proposal::New {
            workspace,
            branch,
            repositories,
            to_clone,
            starts_from: branches_in(starts_from),
        },
        core::Proposal::Checkout {
            workspace,
            branch,
            repositories,
            to_clone,
            stands,
        } => api::Proposal::Checkout {
            workspace,
            branch,
            repositories,
            to_clone,
            stands: branches_in(stands),
        },
        core::Proposal::Open { workspace, branch } => api::Proposal::Open { workspace, branch },
        core::Proposal::CheckedOutAt { branch, path } => api::Proposal::CheckedOutAt {
            branch,
            path: readable(&path),
        },
        core::Proposal::OfItem { item, makes } => api::Proposal::OfItem {
            item: forge_item(item),
            makes: Box::new(proposed(*makes)),
        },
        core::Proposal::Refused { item, error } => api::Proposal::Refused {
            item: forge_item(item),
            error: Box::new(start_error(*error)),
        },
        core::Proposal::NoneFound { error } => api::Proposal::NoneFound {
            error: Box::new(start_error(*error)),
        },
    }
}

fn forge_item(item: core::ForgeItem) -> api::ForgeItem {
    api::ForgeItem {
        repository: item.repository,
        number: item.number,
        title: item.title,
        author: item.author,
        kind: match item.kind {
            core::ItemKind::Issue { state } => api::ItemKind::Issue {
                state: match state {
                    core::IssueState::Open => api::IssueState::Open,
                    core::IssueState::Closed => api::IssueState::Closed,
                },
            },
            core::ItemKind::PullRequest {
                state,
                branch,
                base,
                from_fork,
            } => api::ItemKind::PullRequest {
                state: match state {
                    core::PullRequestState::Open => api::PullRequestState::Open,
                    core::PullRequestState::Draft => api::PullRequestState::Draft,
                    core::PullRequestState::Merged => api::PullRequestState::Merged,
                    core::PullRequestState::Closed => api::PullRequestState::Closed,
                },
                branch,
                base,
                from_fork,
            },
        },
        as_of: item.as_of,
    }
}

fn branches_in(branches: Vec<core::BranchIn>) -> Vec<api::BranchIn> {
    let branches = branches.into_iter().map(|it| api::BranchIn {
        repository: it.repository,
        branch: it.branch,
        standing: match it.standing {
            core::Standing::NotOnOrigin => api::Standing::NotOnOrigin,
            core::Standing::OnOriginAlone => api::Standing::OnOriginAlone,
            core::Standing::NotFetched => api::Standing::NotFetched,
            core::Standing::Both { ahead, behind } => api::Standing::Both { ahead, behind },
        },
    });
    branches.collect()
}

pub(crate) fn branches(branches: core::BranchesToStartFrom) -> api::BranchesToStartFrom {
    let of_repository = |it: core::RepositoryBranches| api::RepositoryBranches {
        repository: it.repository,
        branches: it.branches,
    };
    api::BranchesToStartFrom {
        repositories: branches
            .repositories
            .into_iter()
            .map(of_repository)
            .collect(),
        base: branches.base,
    }
}

pub(crate) fn start_error(error: core::StartWorkspaceError) -> api::StartWorkspaceError {
    use api::StartWorkspaceError as Wire;
    use core::StartWorkspaceError as Core;
    match error {
        Core::NoProject { project } => Wire::UnknownProject { project },
        Core::OnOtherHub { project, hub } => Wire::OnOtherHub { project, hub },
        Core::NotLoaded { project } => Wire::NotLoaded { project },
        Core::Unavailable { project, error } => Wire::Unavailable {
            project,
            reason: unavailable(error),
        },
        Core::NoDirectory { project } => Wire::NoDirectory { project },
        Core::NoMachine { machine } => Wire::CannotPlace { machine },
        Core::InCheckout { path } => Wire::InCheckout {
            path: readable(&path),
        },
        Core::NoRepository { project } => Wire::NoRepository { project },
        Core::NoOrigin {
            ref project,
            ref clones,
        } => Wire::NoOrigin {
            project: project.clone(),
            clones: clones.iter().map(|it| readable(it)).collect(),
            reason: error.to_string(),
        },
        Core::NotOfProject {
            repository,
            project,
        } => Wire::NotOfProject {
            repository,
            project,
        },
        Core::NotCloned { machine, error } => Wire::NotCloned {
            machine,
            reason: error.to_string(),
        },
        Core::SameDirectory { name } => Wire::SameDirectory { name },
        Core::NoParent { parent, project } => Wire::UnknownParent { parent, project },
        Core::NoBase { branch } => Wire::UnknownBase { branch },
        Core::NoName => Wire::NoName,
        Core::NameTaken { workspace } => Wire::NameTaken { workspace },
        Core::PathTaken { path } => Wire::PathTaken {
            path: readable(&path),
        },
        Core::BranchInTheWay { branch, other } => Wire::BranchInTheWay { branch, other },
        Core::NotRead { error } => Wire::NotStarted {
            reason: error.to_string(),
        },
        Core::NotKept { error } => Wire::NotStarted {
            reason: error.to_string(),
        },
        Core::BranchElsewhere { branch, path } => Wire::CheckedOut {
            branch,
            path: readable(&path),
        },
        Core::NoBranch { branch } => Wire::UnknownBranch { branch },
        Core::BranchTaken { branch } => Wire::BranchTaken { branch },
        Core::NotFetched { branch, error } => Wire::NotFetched {
            branch,
            reason: error.reason,
        },
        Core::NoReference { error } => Wire::NoReference {
            reason: error.to_string(),
        },
        Core::NoRepositoryCalled { called, project } => {
            Wire::NoRepositoryCalled { called, project }
        }
        Core::OfOtherProject {
            repository,
            project,
        } => Wire::OfOtherProject {
            repository,
            project,
        },
        Core::OfNoProject { repository } => Wire::OfNoProject { repository },
        Core::NoItem {
            number,
            repositories,
        } => Wire::NoItem {
            number,
            repositories,
        },
        Core::NotLookedUp { number, reason } => Wire::NotLookedUp { number, reason },
        Core::ForgeSwitchedOff { number, host } => Wire::ForgeSwitchedOff { number, host },
        Core::NoForge { repository } => Wire::NoForge { repository },
        Core::FromFork { number } => Wire::FromFork { number },
        Core::HasItsBranch { number, branch } => Wire::HasItsBranch { number, branch },
        Core::NoBranchName { error } => Wire::NoBranchName {
            reason: error.to_string(),
        },
        Core::TakenBack { error, directory } => Wire::NotStarted {
            reason: match directory {
                Some(directory) => format!("{error}. The directory {directory}"),
                None => error.to_string(),
            },
        },
        Core::NotMade { workspace, error } => Wire::NotFinished {
            workspace,
            reason: error.to_string(),
        },
        Core::MadeNotKept { workspace, error } => Wire::NotFinished {
            workspace,
            reason: error.to_string(),
        },
    }
}

pub(crate) fn add_error(error: core::AddRepositoryError) -> api::AddRepositoryError {
    use api::AddRepositoryError as Wire;
    use core::{AddRepositoryError as Core, StartWorkspaceError as Start};
    match error {
        Core::NoWorkspace { workspace } => Wire::UnknownWorkspace { workspace },
        Core::Unreadable { workspace, reason } => Wire::Unreadable { workspace, reason },
        Core::OnOtherMachine { workspace, machine } => Wire::OnOtherMachine { workspace, machine },
        Core::Ended { workspace } => Wire::HasEnded { workspace },
        Core::Unfinished { workspace } => Wire::IsUnfinished { workspace },
        Core::HasRepository {
            workspace,
            repository,
        } => Wire::HasRepository {
            workspace,
            repository,
        },
        Core::IsWorktree { workspace } => Wire::IsWorktree { workspace },
        Core::PathTaken { path } => Wire::PathTaken {
            path: readable(&path),
        },
        Core::Refused { error } => match *error {
            Start::NotOfProject {
                repository,
                project,
            } => Wire::UnknownRepository {
                repository,
                project,
            },
            Start::BranchElsewhere { branch, path } => Wire::CheckedOutAt {
                branch,
                path: readable(&path),
            },
            error => Wire::NotStarted {
                reason: error.to_string(),
            },
        },
        Core::NotKept { error, .. } => Wire::NotStarted {
            reason: error.to_string(),
        },
        Core::TakenBack { error, .. } => Wire::NotStarted {
            reason: error.to_string(),
        },
        Core::NotMade {
            workspace, error, ..
        } => Wire::NotFinished {
            workspace,
            reason: error.to_string(),
        },
        Core::MadeNotKept {
            workspace, error, ..
        } => Wire::NotFinished {
            workspace,
            reason: error.to_string(),
        },
    }
}

pub(crate) fn adopt_error(error: core::AdoptError) -> api::AdoptWorktreeError {
    use api::AdoptWorktreeError as Wire;
    use core::AdoptError as Core;
    match error {
        Core::NoWorktree { path } => Wire::UnknownWorktree {
            path: readable(&path),
        },
        Core::NotRead { path, reason } => Wire::NotRead {
            path: readable(&path),
            reason,
        },
        Core::NoProject { path } => Wire::NoProject {
            path: readable(&path),
        },
        Core::Adopted { path, workspace } => Wire::Adopted {
            path: readable(&path),
            workspace,
        },
        Core::NotLoaded { project } => Wire::NotLoaded { project },
        Core::Unavailable { project, error } => Wire::Unavailable {
            project,
            reason: unavailable(error),
        },
        Core::NoFolderName { directory } => Wire::NoFolderName { directory },
        Core::NoName { path } => Wire::NoName {
            path: readable(&path),
        },
        Core::NameTaken { workspace } => Wire::NameTaken { workspace },
        Core::BranchTaken { branch, workspace } => Wire::BranchTaken { branch, workspace },
        Core::NotKept { error } => Wire::NotKept {
            reason: error.reason,
        },
        Core::NotEnrolled { workspace, error } => Wire::SessionsNotKept {
            workspace,
            reason: error.reason,
        },
    }
}

pub(crate) fn end_error(error: core::EndWorkspaceError) -> api::EndWorkspaceError {
    use api::EndWorkspaceError as Wire;
    use core::EndWorkspaceError as Core;
    match error {
        Core::NoWorkspace { workspace } => Wire::UnknownWorkspace { workspace },
        Core::NotLoaded { project } => Wire::NotLoaded { project },
        Core::Unavailable { project, error } => Wire::Unavailable {
            project,
            reason: unavailable(error),
        },
        Core::Unreadable { workspace, reason } => Wire::Unreadable { workspace, reason },
        Core::OnOtherMachine { workspace, machine } => Wire::OnOtherMachine { workspace, machine },
        Core::NoDirectory { project } => Wire::NoDirectory { project },
        Core::IsClone { workspace, path } => Wire::IsClone {
            workspace,
            path: readable(&path),
        },
        Core::ConsentNeeded {
            workspace,
            to_give_up,
            unfinished,
        } => Wire::ConsentNeeded {
            workspace,
            to_give_up: self::to_give_up(*to_give_up),
            unfinished: unfinished.map(|end| match end {
                End::Archive => api::UnfinishedEnd::Archiving,
                End::Remove => api::UnfinishedEnd::Removing,
            }),
        },
        Core::FoundAgain { workspace, path } => Wire::FoundAgain {
            workspace,
            path: readable(&path),
        },
        Core::HoldsWorkspace { ref workspace, .. }
        | Core::OccupantsNotRead { ref workspace, .. } => Wire::NotEnded {
            workspace: workspace.clone(),
            reason: error.to_string(),
            worktrees: Vec::new(),
        },
        Core::NotTakenBack {
            ref workspace,
            error: ref refused,
            ..
        } => Wire::NotEnded {
            workspace: workspace.clone(),
            reason: error.to_string(),
            worktrees: match refused.as_ref() {
                Core::WorktreeLeft { left, .. } => left.iter().map(|path| readable(path)).collect(),
                _ => Vec::new(),
            },
        },
        Core::NotKept { workspace, error } => Wire::NotEnded {
            workspace,
            reason: error.to_string(),
            worktrees: Vec::new(),
        },
        Core::Occupied { workspace, error } => Wire::NotEnded {
            workspace,
            reason: error.to_string(),
            worktrees: Vec::new(),
        },
        Core::WorktreeLeft {
            workspace,
            error,
            left,
        } => Wire::NotEnded {
            workspace,
            reason: error.to_string(),
            worktrees: left.iter().map(|path| readable(path)).collect(),
        },
    }
}

pub(crate) fn rename_error(error: core::RenameWorkspaceError) -> api::RenameWorkspaceError {
    use api::RenameWorkspaceError as Wire;
    use core::{RenameWorkspaceError as Core, WorkspaceTitleError};
    match error {
        Core::NoWorkspace { workspace } => Wire::UnknownWorkspace { workspace },
        Core::NotLoaded { project } => Wire::NotLoaded { project },
        Core::Unavailable { project, error } => Wire::Unavailable {
            project,
            reason: error.reason,
        },
        Core::Unreadable { workspace, reason } => Wire::Unreadable { workspace, reason },
        Core::InvalidTitle { error } => match error {
            WorkspaceTitleError::Empty => Wire::NoTitle,
            WorkspaceTitleError::TooLong { length, longest } => {
                Wire::TitleTooLong { length, longest }
            }
            WorkspaceTitleError::ControlCharacter { title } => Wire::ControlCharacter { title },
        },
        Core::NotKept { workspace, error } => Wire::NotKept {
            workspace,
            reason: error.reason,
        },
    }
}

pub(crate) fn forget_error(error: core::ForgetWorkspaceError) -> api::ForgetWorkspaceError {
    use api::ForgetWorkspaceError as Wire;
    use core::ForgetWorkspaceError as Core;
    match error {
        Core::NoWorkspace { workspace } => Wire::UnknownWorkspace { workspace },
        Core::NotLoaded { project } => Wire::NotLoaded { project },
        Core::Unavailable { project, error } => Wire::Unavailable {
            project,
            reason: error.reason,
        },
        Core::Readable { workspace } => Wire::Readable { workspace },
        Core::NotForgotten { workspace, error } => Wire::NotForgotten {
            workspace,
            reason: error.reason,
        },
    }
}

pub(crate) fn removed(removed: core::Removed) -> api::Removed {
    api::Removed {
        path: readable(&removed.path),
        pull_request: removed.merged,
        left: removed.left.map(left_behind),
    }
}

pub(crate) fn left_behind(left: core::LeftBehind) -> api::LeftBehind {
    api::LeftBehind {
        path: readable(&left.path),
        reason: left.reason,
    }
}

pub(crate) fn cleaned(path: PathBuf, cleaned: &core::Cleaned) -> api::Cleaned {
    api::Cleaned {
        path,
        bytes: cleaned.bytes,
        kept: cleaned.kept.iter().map(|path| readable(path)).collect(),
    }
}

fn sessions_there(occupants: BTreeSet<core::Occupant>) -> Vec<api::SessionThere> {
    let each = occupants.into_iter().map(|it| api::SessionThere {
        id: it.id,
        terminal: it.name,
    });
    each.collect()
}

pub(crate) fn remove_error(error: core::RemoveCheckoutError) -> api::RemoveWorktreeError {
    use api::RemoveWorktreeError as Wire;
    use core::RemoveCheckoutError as Core;
    match error {
        Core::NoWorktree { path } => Wire::UnknownWorktree {
            path: readable(&path),
        },
        Core::NotRead { path, reason } => Wire::NotRead {
            path: readable(&path),
            reason,
        },
        Core::NoProject { path } => Wire::NoProject {
            path: readable(&path),
        },
        Core::NotLoaded { project } => Wire::NotLoaded { project },
        Core::Unavailable { project, error } => Wire::Unavailable {
            project,
            reason: unavailable(error),
        },
        Core::IsWorkspace { path, workspace } => Wire::IsWorkspace {
            path: readable(&path),
            workspace,
        },
        Core::IsClone { path } => Wire::IsClone {
            path: readable(&path),
        },
        Core::IsNoClone { path } => Wire::IsNoClone {
            path: readable(&path),
        },
        Core::HoldsWorkspace { path, workspace } => Wire::HoldsWorkspace {
            path: readable(&path),
            workspace,
        },
        Core::Occupied { path, occupants } => Wire::HoldsSessions {
            path: readable(&path),
            sessions: sessions_there(occupants),
        },
        Core::ConsentNeeded { path, to_give_up } => Wire::ConsentNeeded {
            path: readable(&path),
            to_give_up: self::to_give_up(*to_give_up),
        },
        Core::NotRemoved {
            path,
            reason,
            ended,
            files,
        } => Wire::NotRemoved {
            path: readable(&path),
            reason,
            ended: sessions_there(ended),
            files: match files {
                core::FilesLeft::All => api::FilesLeft::All,
                core::FilesLeft::MaybeNotAll => api::FilesLeft::MaybeNotAll,
            },
        },
    }
}

fn to_give_up(to_give_up: core::ToGiveUp) -> Box<api::ToGiveUp> {
    let core::ToGiveUp {
        work,
        merged,
        nested,
        worktrees,
        not_read,
        not_found,
        without_git,
        working,
        may_work,
    } = to_give_up;
    Box::new(api::ToGiveUp {
        work: work
            .iter()
            .map(|at| work_to_lose(at, merged.get(&at.path)))
            .collect(),
        nested: nested.into_iter().map(self::nested).collect(),
        worktrees: worktrees.iter().map(|path| readable(path)).collect(),
        not_read: unknown(not_read),
        not_found: unknown(not_found),
        without_git: without_git.iter().map(|path| readable(path)).collect(),
        working: sessions_there(working),
        may_work: sessions_there(may_work),
    })
}

fn unknown(places: Vec<core::Unknown>) -> Vec<api::Unknown> {
    let unknown = |it: core::Unknown| api::Unknown {
        path: readable(&it.path),
        reason: it.reason,
    };
    places.into_iter().map(unknown).collect()
}

pub(crate) fn merged_worktrees(merged: &BTreeMap<PathBuf, u64>) -> Vec<api::MergedWorktree> {
    let each = merged
        .iter()
        .map(|(path, pull_request)| api::MergedWorktree {
            path: readable(path),
            pull_request: *pull_request,
        });
    each.collect()
}

fn merged_at(merged: &core::MergedAt) -> api::MergedAt {
    match merged {
        core::MergedAt::Merged { pull_request } => api::MergedAt::Merged {
            pull_request: *pull_request,
        },
        core::MergedAt::NotMerged { repository, branch } => api::MergedAt::NotMerged {
            repository: repository.clone(),
            branch: branch.clone(),
        },
        core::MergedAt::NotAnswered { reason } => api::MergedAt::NotAnswered {
            reason: reason.clone(),
        },
        core::MergedAt::NoForge => api::MergedAt::NoForge,
    }
}

fn work_to_lose(at: &core::WorkAt, merged: Option<&core::MergedAt>) -> api::WorkToLose {
    api::WorkToLose {
        path: readable(&at.path),
        uncommitted: at.work.uncommitted,
        unpushed: at.work.unpushed,
        only_tagged: at.work.only_tagged,
        merged: merged.map(merged_at),
    }
}

fn nested(nested: core::Nested) -> api::NestedRepository {
    api::NestedRepository {
        path: readable(&nested.path),
        work: match nested.work {
            Ok(work) => api::NestedWork::Read {
                uncommitted: work.uncommitted,
                unpushed: work.unpushed,
                only_tagged: work.only_tagged,
            },
            Err(core::NestedNotKnown::NotRead { reason }) => {
                api::NestedWork::NotRead { not_read: reason }
            }
            Err(core::NestedNotKnown::LostItsGit { workspace }) => api::NestedWork::Folder {
                folder_of: workspace,
            },
        },
    }
}
