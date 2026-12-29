//! The rows of the workspaces and the checkouts in the projects, next to the rows of what is in none.
//!
//! It reads nothing: it is handed the tree of the workspaces and what the machine knows of its checkouts and sessions.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use komrade_kernel::{BranchName, ProjectName, Repository, WorkspaceAddress};
use komrade_review::{ChangeId, LocalHead};
use komrade_review_inbox::{Adoption, Attachment, GroupId, RowId, StatedGroup, StatedRow};
use komrade_workspaces::{Contents, ListedWorkspace, Tree, Unfinished, WorkspaceRepository};

use crate::checkouts::{
    AliveTerminals, BranchHead, Checkout, LivingSession, active_at, branch, local_head, row_id,
    terminal_at,
};

/// What the machine knows of its checkouts and its sessions, for the rows.
pub(crate) struct Known<'a> {
    /// The checkouts that are there, by their directory.
    pub(crate) checkouts: &'a HashMap<PathBuf, Checkout>,
    pub(crate) sessions: &'a [LivingSession],
    /// The repository that each clone is of, by its git directory.
    pub(crate) repositories: &'a HashMap<PathBuf, Repository>,
    /// The head of each branch of each clone, by its git directory.
    pub(crate) heads: &'a HashMap<PathBuf, HashMap<String, BranchHead>>,
    pub(crate) alive: &'a AliveTerminals,
}

/// Where in a project a row is: what the lines above it say of it when it is an item.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Spot {
    project: ProjectName,
    folders: Vec<String>,
    /// What it is called in the last of the folders.
    name: String,
}

impl Spot {
    fn of(address: &WorkspaceAddress) -> Self {
        Self {
            project: address.project.clone(),
            folders: address.folders.iter().map(ToString::to_string).collect(),
            name: address.name.to_string(),
        }
    }

    fn whole(&self) -> String {
        [
            &[self.project.to_string()],
            self.folders.as_slice(),
            std::slice::from_ref(&self.name),
        ]
        .concat()
        .join("/")
    }

    fn group(&self) -> StatedGroup {
        group_of(&self.project)
    }
}

/// The group of what is in `project`.
pub(crate) fn group_of(project: &ProjectName) -> StatedGroup {
    StatedGroup {
        id: GroupId::new(&format!("project:{project}")),
        title: Some(project.to_string()),
    }
}

/// A row before it is known what it is listed under.
struct Drawn<'a> {
    row: StatedRow,
    /// None for a checkout in no project: its group and its title are the ones it had.
    spot: Option<Spot>,
    /// The directory that is its own, when it has one here.
    directory: Option<PathBuf>,
    sessions: Vec<&'a LivingSession>,
    /// The workspace that its own was started from.
    kept_parent: Option<&'a WorkspaceAddress>,
    /// The workspace that it is the row of.
    workspace: Option<&'a WorkspaceAddress>,
    /// The rows of the repositories of the workspace, when its directory holds their worktrees.
    repositories: Vec<StatedRow>,
}

/// The rows of the workspaces in `tree`, then the ones of the checkouts in its projects that are none, and then
/// `outside`, the ones of the checkouts that are in no project.
///
/// - A workspace has one row, whether its machine knows its checkout or not. It has the name that the row of its
///   checkout had, so what is selected and folded stays when a worktree is adopted. Where somebody else's checkout is
///   in its directory, that one keeps its own row and its name.
/// - Its group is its project, and it is in the folders of its address.
/// - The sessions whose place it is are attached to it, and the ones with no place that live in its directory.
/// - A workspace whose directory is its worktree attaches the branch that is checked out, and the last one of its record
///   when no checkout is known. One whose directory holds its worktrees has a row under it for each repository, with the
///   branch of that one.
/// - It is listed under the workspace that it was started from, else under the row of the session that started one of
///   its sessions. What is not listed has nothing under it: an archived workspace has no row.
/// - A checkout below the directory of a project is listed in that project, in its folders, also before it is adopted, and
///   its row says so while it is not.
/// - One that `outside` states too is listed once, as its project has it.
/// - One that is not there any more has no row, and one that an archived workspace left where it was has none either,
///   unless the tree says that it was discovered there since: that one is somebody's.
///
/// With no project the rows are `outside`, as they are.
pub(crate) fn with_workspaces(
    outside: Vec<StatedRow>,
    known: &Known<'_>,
    tree: &Tree,
) -> Vec<StatedRow> {
    if tree.projects.is_empty() {
        return outside;
    }
    let contents = in_folders(tree);
    let (workspaces, archived): (Vec<&ListedWorkspace>, Vec<&ListedWorkspace>) = contents
        .iter()
        .flat_map(|within| &within.contents.workspaces)
        .partition(|listed| listed.workspace.may_have_worktrees());
    let discovered: BTreeMap<&Path, Spot> = contents
        .iter()
        .flat_map(|within| {
            within
                .contents
                .discovered
                .iter()
                .map(move |it| (within, it))
        })
        .map(|(within, found)| {
            let path = found.worktree.path.as_path();
            (path, spot_of(path, within, &workspaces))
        })
        .collect();

    let taken: BTreeSet<PathBuf> = workspaces.iter().flat_map(|it| own_paths(it)).collect();
    let left: BTreeSet<PathBuf> = archived.iter().flat_map(|it| own_paths(it)).collect();
    let is_there = |path: &Path| known.checkouts.contains_key(path);
    let is_of_the_tree =
        |path: &Path| taken.contains(path) || left.contains(path) || discovered.contains_key(path);

    let mut drawn: Vec<Drawn<'_>> = workspaces
        .iter()
        .map(|listed| known.workspace(listed, &workspaces))
        .collect();
    for (path, spot) in &discovered {
        if let Some(checkout) = known
            .checkouts
            .get(*path)
            .filter(|_| !taken.contains(*path))
        {
            let row = known.row_of(checkout, &spot.name);
            let path = Some(checkout.path.clone());
            drawn.push(known.checkout(row, path, Some(spot.clone()), &workspaces));
        }
    }
    for row in outside {
        let path = path_of(&row);
        if path
            .as_deref()
            .is_none_or(|path| is_there(path) && !is_of_the_tree(path))
        {
            drawn.push(known.checkout(row, path, None, &workspaces));
        }
    }
    listed_under_each_other(drawn)
}

/// What is directly in one folder of a project, or in the project itself.
struct Within<'a> {
    project: &'a ProjectName,
    folders: Vec<String>,
    contents: &'a Contents,
}

/// Every project and every folder of `tree`, each before the folders in it.
fn in_folders(tree: &Tree) -> Vec<Within<'_>> {
    let projects = tree.projects.iter().rev().map(|project| Within {
        project: &project.name,
        folders: Vec::new(),
        contents: &project.contents,
    });
    let mut pending: Vec<Within<'_>> = projects.collect();
    let mut every = Vec::new();
    while let Some(within) = pending.pop() {
        let folders = within.contents.folders.iter().rev();
        pending.extend(folders.map(|folder| Within {
            project: within.project,
            folders: [within.folders.as_slice(), &[folder.name.to_string()]].concat(),
            contents: &folder.contents,
        }));
        every.push(within);
    }
    every
}

/// Where the checkout at `path` is, which nobody adopted. One in the directory of a workspace is next to it, by the
/// name of both: the workspace is no folder.
///
/// Everything in a project is in a workspace that is the directory of the project itself, so that one does not count.
fn spot_of(path: &Path, within: &Within<'_>, workspaces: &[&ListedWorkspace]) -> Spot {
    let is_the_project =
        |it: &ListedWorkspace| it.workspace.directory.as_path().as_os_str().is_empty();
    let around = workspaces
        .iter()
        .filter(|listed| !is_the_project(listed))
        .filter_map(|listed| Some((listed, own_directory(listed)?)))
        .filter(|(_, directory)| path != *directory && path.starts_with(directory))
        .max_by_key(|(_, directory)| directory.components().count());
    match around {
        Some((listed, directory)) => {
            let below = path.strip_prefix(directory).unwrap_or(path).display();
            let workspace = Spot::of(&listed.workspace.address);
            Spot {
                name: format!("{}/{below}", workspace.name),
                ..workspace
            }
        }
        None => Spot {
            project: within.project.clone(),
            folders: within.folders.clone(),
            name: path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            ),
        },
    }
}

/// The directory of `listed` on this machine, unless somebody else's checkout is there.
fn own_directory(listed: &ListedWorkspace) -> Option<&Path> {
    listed
        .directory
        .as_deref()
        .filter(|directory| !listed.of_others.iter().any(|it| it == directory))
}

/// The directory of each repository of `listed` that is its own, by the repository: its directory itself for the one
/// it has, and one in it for each when it holds the worktrees.
fn own_checkouts(listed: &ListedWorkspace) -> Vec<(Option<&WorkspaceRepository>, Option<PathBuf>)> {
    let own = |path: PathBuf| (!listed.of_others.contains(&path)).then_some(path);
    let workspace = &listed.workspace;
    if !workspace.has_directory_above() {
        let directory = listed.directory.clone().and_then(own);
        return vec![(workspace.repositories.first(), directory)];
    }
    let at = |touched: &WorkspaceRepository| {
        let directory = listed.directory.as_ref()?;
        own(directory.join(touched.repository.name()))
    };
    let touched = workspace.repositories.iter();
    touched.map(|it| (Some(it), at(it))).collect()
}

/// Every directory that is `listed`'s own.
fn own_paths(listed: &ListedWorkspace) -> impl Iterator<Item = PathBuf> {
    let of_repositories = own_checkouts(listed).into_iter().filter_map(|(_, at)| at);
    let directory = own_directory(listed).map(Path::to_path_buf);
    directory.into_iter().chain(of_repositories)
}

/// Every directory in which `tree` knows of a worktree, or of a workspace that may be about to have one there.
pub(crate) fn known_directories(tree: &Tree) -> BTreeSet<PathBuf> {
    let mut known: BTreeSet<PathBuf> = tree
        .outside
        .iter()
        .map(|it| it.worktree.path.clone())
        .collect();
    for within in in_folders(tree) {
        let workspaces = within.contents.workspaces.iter();
        for listed in workspaces.filter(|it| it.workspace.may_have_worktrees()) {
            known.extend(own_paths(listed));
            known.extend(listed.of_others.iter().cloned());
            known.extend(listed.worktrees.iter().map(|it| it.path.clone()));
        }
        let discovered = within.contents.discovered.iter();
        known.extend(discovered.map(|it| it.worktree.path.clone()));
    }
    known
}

/// Whether a worktree that the last search found is not there, and no workspace is about to make or remove it.
pub(crate) fn has_one_that_is_gone(tree: &Tree) -> bool {
    let mut outside = tree.outside.iter();
    outside.any(|it| !it.worktree.path.exists())
        || in_folders(tree).iter().any(|within| {
            let settled = within.contents.workspaces.iter();
            let settled = settled.filter(|it| it.workspace.unfinished.is_none());
            let of_workspaces = settled.flat_map(|it| &it.worktrees);
            let discovered = within.contents.discovered.iter().map(|it| &it.worktree);
            of_workspaces.chain(discovered).any(|it| !it.path.exists())
        })
}

fn path_of(row: &StatedRow) -> Option<PathBuf> {
    row.attachments.iter().find_map(|it| match it {
        Attachment::Worktree { path } => Some(path.clone()),
        _ => None,
    })
}

fn attached(session: &LivingSession) -> Attachment {
    Attachment::Session {
        id: session.id.clone(),
        name: session.name.clone(),
    }
}

impl<'a> Known<'a> {
    /// The sessions that live in the directory `path`.
    pub(crate) fn living_at(&self, path: &Path) -> impl Iterator<Item = &'a LivingSession> {
        self.sessions.iter().filter(move |it| it.worktree == path)
    }

    /// The row of `checkout`, called `title`, with nothing of where it is listed.
    ///
    /// The checkout and the sessions that live in it are attached, and the branch it has checked out, when it has one
    /// and its clone is of a known repository. A session says which branch that one was started from only while its
    /// checkout is still on the session's branch.
    pub(crate) fn row_of(&self, checkout: &Checkout, title: &str) -> StatedRow {
        let path = &checkout.path;
        let living: Vec<&LivingSession> = self.living_at(path).collect();
        let mut attachments = vec![Attachment::Worktree { path: path.clone() }];
        attachments.extend(living.iter().map(|session| attached(session)));
        attachments.extend(branch(checkout, &living, self.repositories));
        StatedRow {
            attachments,
            head: local_head(checkout, self.heads),
            started_at: living.iter().map(|session| session.started_at).max(),
            active_at: terminal_at(self.alive, path).and_then(|(_, terminal)| active_at(terminal)),
            ..StatedRow::new(row_id(path), title)
        }
    }

    /// Whether `session` lives in `listed`, one of `workspaces`: by its place, and by its directory when its place is
    /// none of them.
    fn lives_in(
        session: &LivingSession,
        listed: &ListedWorkspace,
        workspaces: &[&ListedWorkspace],
    ) -> bool {
        let place = session
            .workspace
            .as_ref()
            .filter(|place| workspaces.iter().any(|it| it.workspace.address == **place));
        match place {
            Some(place) => *place == listed.workspace.address,
            None => own_paths(listed).any(|path| path == session.worktree),
        }
    }

    fn workspace(&self, listed: &'a ListedWorkspace, all: &[&ListedWorkspace]) -> Drawn<'a> {
        let workspace = &listed.workspace;
        let address = &workspace.address;
        let spot = Spot::of(address);
        let directory = own_directory(listed).map(Path::to_path_buf);
        let id = match &directory {
            Some(directory) => row_id(directory),
            None => RowId::new(&format!("workspace:{address}")),
        };
        let sessions: Vec<&LivingSession> = self
            .sessions
            .iter()
            .filter(|session| Self::lives_in(session, listed, all))
            .collect();
        let mut attachments: Vec<Attachment> = directory
            .iter()
            .map(|path| Attachment::Worktree { path: path.clone() })
            .collect();
        attachments.extend(sessions.iter().map(|session| attached(session)));

        let mut head = None;
        let mut repositories = Vec::new();
        for (touched, path) in own_checkouts(listed) {
            let (branch, local) = self.checked_out(touched, path.as_deref(), &sessions);
            let Some(touched) = touched.filter(|_| workspace.has_directory_above()) else {
                attachments.extend(branch);
                head = local;
                continue;
            };
            let name = touched.repository.name();
            let worktree = path.clone().map(|path| Attachment::Worktree { path });
            let id = match &path {
                Some(path) => row_id(path),
                None => RowId::new(&format!("workspace:{address}/{name}")),
            };
            repositories.push(StatedRow {
                group: Some(spot.group()),
                folders: [spot.folders.as_slice(), std::slice::from_ref(&spot.name)].concat(),
                full_title: Some(format!("{address}/{name}")),
                attachments: worktree.into_iter().chain(branch).collect(),
                head: local,
                badges: is_joining(listed, touched)
                    .map(str::to_owned)
                    .into_iter()
                    .collect(),
                ..StatedRow::new(id, name)
            });
        }

        let of_the_directory = directory
            .as_deref()
            .and_then(|directory| terminal_at(self.alive, directory));
        let of_the_sessions = self
            .alive
            .iter()
            .filter(|(name, _)| sessions.iter().any(|it| it.name == name.as_str()));
        let terminals = of_the_sessions.chain(of_the_directory);
        Drawn {
            row: StatedRow {
                badges: unfinished(listed).map(str::to_owned).into_iter().collect(),
                can_join: listed.can_join.clone(),
                attachments,
                head,
                started_at: sessions.iter().map(|session| session.started_at).max(),
                active_at: terminals
                    .filter_map(|(_, terminal)| active_at(terminal))
                    .max(),
                ..StatedRow::new(id, &spot.name)
            },
            spot: Some(spot),
            directory,
            sessions,
            kept_parent: workspace.parent.as_ref(),
            workspace: Some(address),
            repositories,
        }
    }

    /// The branch that is checked out at `path`, the checkout of `touched`, with its head: the last branch of the record
    /// and no head when no checkout is known there.
    fn checked_out(
        &self,
        touched: Option<&WorkspaceRepository>,
        path: Option<&Path>,
        sessions: &[&LivingSession],
    ) -> (Option<Attachment>, Option<LocalHead>) {
        let Some(checkout) = path.and_then(|path| self.checkouts.get(path)) else {
            let of_the_record = touched.and_then(|touched| {
                let branch = touched.branches.last()?.clone();
                Some(Attachment::Branch {
                    base: base_of(touched, &branch),
                    change: ChangeId {
                        repository: touched.repository.clone(),
                        branch,
                    },
                })
            });
            return (of_the_record, None);
        };
        let attached = branch(checkout, sessions, self.repositories).map(|it| match it {
            Attachment::Branch { change, base } => Attachment::Branch {
                base: touched
                    .and_then(|touched| base_of(touched, &change.branch))
                    .or(base),
                change,
            },
            other => other,
        });
        (attached, local_head(checkout, self.heads))
    }

    /// The row of a checkout at `path` that is no workspace, without the sessions whose place is a workspace.
    fn checkout(
        &self,
        mut row: StatedRow,
        path: Option<PathBuf>,
        spot: Option<Spot>,
        workspaces: &[&ListedWorkspace],
    ) -> Drawn<'a> {
        let at_home = |session: &LivingSession| {
            !workspaces
                .iter()
                .any(|listed| Self::lives_in(session, listed, workspaces))
        };
        let (sessions, of_workspaces): (Vec<_>, Vec<_>) = self
            .sessions
            .iter()
            .filter(|session| Some(&session.worktree) == path.as_ref())
            .partition(|session| at_home(session));
        row.attachments.retain(|attachment| {
            !of_workspaces
                .iter()
                .any(|session| attached(session) == *attachment)
        });
        // Only a worktree that a project has discovered has a spot here.
        row.adoption = spot.is_some().then_some(Adoption::NotAdopted);
        Drawn {
            row,
            spot,
            directory: path,
            sessions,
            kept_parent: None,
            workspace: None,
            repositories: Vec::new(),
        }
    }
}

/// The branch that `branch` of `touched` is on, as the record of its workspace says.
fn base_of(touched: &WorkspaceRepository, branch: &BranchName) -> Option<BranchName> {
    match touched.branches.iter().position(|it| it == branch)? {
        0 => touched.base.clone(),
        at => Some(touched.branches[at - 1].clone()),
    }
}

/// What a workspace says of itself while its worktrees are not all made, or not all gone.
fn unfinished(listed: &ListedWorkspace) -> Option<&'static str> {
    let unfinished = listed.workspace.unfinished.as_ref()?;
    Some(match (unfinished, &listed.not_finished) {
        (_, Some(_)) => "not finished",
        (Unfinished::Making, None) => "being made",
        (Unfinished::Adding { .. }, None) => "a repository joins",
        (Unfinished::Ending { .. }, None) => "being removed",
    })
}

/// What the row of `touched` says while it joins the workspace of `listed`.
fn is_joining(listed: &ListedWorkspace, touched: &WorkspaceRepository) -> Option<&'static str> {
    match &listed.workspace.unfinished {
        Some(Unfinished::Adding { repository }) if *repository == touched.repository => {
            Some(match listed.not_finished {
                Some(_) => "not finished",
                None => "being made",
            })
        }
        _ => None,
    }
}

/// Says of each of `drawn` what it is listed under.
fn listed_under_each_other(drawn: Vec<Drawn<'_>>) -> Vec<StatedRow> {
    let at = |id: &RowId| drawn.iter().position(|it| it.row.id == *id);
    let mut parents: Vec<Option<usize>> = drawn
        .iter()
        .map(|it| {
            let kept = it.kept_parent?;
            drawn.iter().position(|other| other.workspace == Some(kept))
        })
        .collect();
    for (own, it) in drawn.iter().enumerate() {
        if parents[own].is_some() {
            continue;
        }
        let stated = it.row.parent.as_ref().and_then(&at);
        let started = || {
            let started_in = it.sessions.iter().filter_map(|it| it.started_in.as_deref());
            started_in
                .filter_map(|started_in| around(started_in, &drawn, own))
                .next()
        };
        // A session may start another where its own workspace is a child: the parent that was kept is the one.
        parents[own] = stated
            .or_else(started)
            .filter(|parent| !leads_to(*parent, own, &parents));
    }
    let ids: Vec<RowId> = drawn.iter().map(|it| it.row.id.clone()).collect();
    let mut rows = Vec::new();
    for (it, parent) in drawn.into_iter().zip(parents) {
        let mut row = StatedRow {
            parent: parent.map(|parent| ids[parent].clone()),
            ..it.row
        };
        if let Some(spot) = it.spot {
            row.group = Some(spot.group());
            row.full_title = Some(spot.whole());
            row.folders = spot.folders;
            row.title = spot.name;
        }
        let of_repositories = it.repositories.into_iter().map(|under| StatedRow {
            parent: Some(row.id.clone()),
            ..under
        });
        let of_repositories: Vec<StatedRow> = of_repositories.collect();
        rows.push(row);
        rows.extend(of_repositories);
    }
    rows
}

/// The one of `drawn` in whose directory `started_in` is, the deepest, when a session lives in it. Never `own`.
fn around(started_in: &Path, drawn: &[Drawn<'_>], own: usize) -> Option<usize> {
    drawn
        .iter()
        .enumerate()
        .filter(|(at, it)| *at != own && !it.sessions.is_empty())
        .filter_map(|(at, it)| Some((at, it.directory.as_deref()?)))
        .filter(|(_, directory)| started_in.starts_with(directory))
        .max_by_key(|(_, directory)| directory.components().count())
        .map(|(at, _)| at)
}

/// Whether what `from` is listed under, as far as `parents` say, leads to `to`.
fn leads_to(from: usize, to: usize, parents: &[Option<usize>]) -> bool {
    let mut at = Some(from);
    for _ in 0..=parents.len() {
        match at {
            Some(row) if row == to => return true,
            Some(row) => at = parents[row],
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use komrade_kernel::{MachineName, RemoteUrl, SessionId};
    use komrade_review::{CommitId, Timestamp};
    use komrade_workspaces::{
        Discovered, Folder, FoundWorktree, Layout, Placement, ProjectStatus, ProjectTree,
        Workspace, WorkspaceDir, WorktreeKind,
    };

    use super::*;

    const WIDGETS: &str = "example.com/acme/widgets";
    const GIZMOS: &str = "example.com/acme/gizmos";
    const ROOT: &str = "/work/platform";
    const COMMIT: &str = "1111111111111111111111111111111111111111";

    fn nine() -> Timestamp {
        chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
    }

    fn at(below: &str) -> PathBuf {
        Path::new(ROOT).join(below)
    }

    /// The git directory of the clone of `repository`.
    fn clone_of(repository: &str) -> PathBuf {
        PathBuf::from(format!("/clones/{repository}/.git"))
    }

    fn touched(repository: &str, branches: &[&str], base: Option<&str>) -> WorkspaceRepository {
        WorkspaceRepository {
            repository: repository.parse().unwrap(),
            branches: branches.iter().map(|it| it.parse().unwrap()).collect(),
            base: base.map(|base| base.parse().unwrap()),
        }
    }

    /// The workspace `platform/<below>` on the branch that is called as it is, in `widgets`.
    fn workspace(below: &str) -> Workspace {
        let name = below.rsplit('/').next().unwrap();
        Workspace {
            metadata: Workspace::with_worktrees(),
            address: format!("platform/{below}").parse().unwrap(),
            machine: MachineName::new("laptop").unwrap(),
            directory: WorkspaceDir::new(Path::new(below)).unwrap(),
            layout: Layout::IsWorktree,
            title: String::new(),
            prompt: None,
            placement: Placement::Anywhere,
            parent: None,
            first_session: None,
            repositories: vec![touched(WIDGETS, &[name], None)],
            placed_at: None,
            archived_at: None,
            unfinished: None,
        }
    }

    fn started_from(parent: &str, workspace: Workspace) -> Workspace {
        Workspace {
            parent: Some(format!("platform/{parent}").parse().unwrap()),
            ..workspace
        }
    }

    fn listed(workspace: Workspace) -> ListedWorkspace {
        ListedWorkspace {
            directory: Some(workspace.directory.below(Path::new(ROOT))),
            workspace,
            worktrees: vec![],
            of_others: vec![],
            can_join: vec![],
            not_finished: None,
        }
    }

    fn discovered(below: &str) -> Discovered {
        Discovered {
            worktree: FoundWorktree {
                path: at(below),
                origin: Some(RemoteUrl::ssh(&WIDGETS.parse().unwrap())),
                branch: None,
                kind: WorktreeKind::Linked,
            },
            project: ProjectName::new("platform").unwrap(),
            proposed: None,
        }
    }

    /// The project `platform` at [`ROOT`], with these in the folders that their addresses and directories say.
    fn platform(workspaces: Vec<ListedWorkspace>, discovered: Vec<Discovered>) -> Tree {
        fn within<'a>(contents: &'a mut Contents, folders: &[String]) -> &'a mut Contents {
            let Some((first, rest)) = folders.split_first() else {
                return contents;
            };
            let found = contents
                .folders
                .iter()
                .position(|it| it.name.to_string() == *first);
            let at = found.unwrap_or_else(|| {
                contents.folders.push(Folder {
                    name: first.parse().unwrap(),
                    contents: Contents::default(),
                });
                contents.folders.len() - 1
            });
            within(&mut contents.folders[at].contents, rest)
        }
        let mut contents = Contents::default();
        for listed in workspaces {
            let folders = Spot::of(&listed.workspace.address).folders;
            within(&mut contents, &folders).workspaces.push(listed);
        }
        for found in discovered {
            let below = found.worktree.path.strip_prefix(ROOT).unwrap();
            let above = below.parent().unwrap().components();
            let folders: Vec<String> = above
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            within(&mut contents, &folders).discovered.push(found);
        }
        Tree {
            projects: vec![ProjectTree {
                name: ProjectName::new("platform").unwrap(),
                status: ProjectStatus::Ready,
                contents,
            }],
            ..Tree::default()
        }
    }

    /// The checkout of `repository` at `path`, on `branch`.
    fn checkout(path: PathBuf, repository: &str, branch: &str) -> Checkout {
        Checkout {
            path,
            branch: Some(branch.to_owned()),
            clone: Some(clone_of(repository)),
        }
    }

    /// The checkout of `widgets` at `below` [`ROOT`], on the branch that is called as its directory.
    fn of_widgets(below: &str) -> Checkout {
        checkout(at(below), WIDGETS, below.rsplit('/').next().unwrap())
    }

    /// The session `id` in `directory`, with no place, started in `started_in`.
    fn session(id: &str, directory: &str, started_in: Option<&str>) -> LivingSession {
        LivingSession {
            id: SessionId::from(id),
            name: id.to_owned(),
            workspace: None,
            worktree: at(directory),
            branch: String::new(),
            started_from: None,
            started_in: started_in.map(at),
            started_at: nine(),
        }
    }

    /// The rows without projects, and with the ones of `tree`, on a machine with these checkouts and sessions.
    /// Every branch is at [`COMMIT`].
    fn before_and_with(
        checkouts: Vec<Checkout>,
        sessions: &[LivingSession],
        tree: &Tree,
    ) -> (Vec<StatedRow>, Vec<StatedRow>) {
        let repositories: HashMap<PathBuf, Repository> = [WIDGETS, GIZMOS]
            .map(|it| (clone_of(it), it.parse().unwrap()))
            .into();
        let mut heads: HashMap<PathBuf, HashMap<String, BranchHead>> = HashMap::new();
        for checkout in &checkouts {
            let head = BranchHead {
                commit: CommitId::new(COMMIT).unwrap(),
                at: nine(),
            };
            heads
                .entry(checkout.clone.clone().unwrap())
                .or_default()
                .insert(checkout.branch.clone().unwrap(), head);
        }
        let there = checkouts.iter().map(|it| (it.path.clone(), it.clone()));
        let known = Known {
            checkouts: &there.collect(),
            sessions,
            repositories: &repositories,
            heads: &heads,
            alive: &AliveTerminals::new(),
        };
        let before: Vec<StatedRow> = checkouts.iter().map(|it| outside(it, &known)).collect();
        let with = with_workspaces(before.clone(), &known, tree);
        (before, with)
    }

    /// The row of `checkout` where no project has it: in the group of its directory.
    fn outside(checkout: &Checkout, known: &Known<'_>) -> StatedRow {
        let title = checkout.path.file_name().unwrap().to_string_lossy();
        let directory = checkout.path.parent().unwrap().display().to_string();
        StatedRow {
            group: Some(StatedGroup {
                id: GroupId::new(&format!("directory:{directory}")),
                title: Some(directory),
            }),
            ..known.row_of(checkout, &title)
        }
    }

    fn with(checkouts: Vec<Checkout>, sessions: &[LivingSession], tree: &Tree) -> Vec<StatedRow> {
        before_and_with(checkouts, sessions, tree).1
    }

    /// Each row on a line: its group, its folders and its title, with the title of the row it is under after `<`.
    fn outline(rows: &[StatedRow]) -> Vec<String> {
        let title_of = |id: &RowId| rows.iter().find(|row| row.id == *id).unwrap().title.clone();
        rows.iter()
            .map(|row| {
                let group = row.group.as_ref().unwrap().title.as_deref().unwrap();
                let under = row.parent.as_ref().map(title_of);
                let under = under.map(|it| format!(" < {it}")).unwrap_or_default();
                let place = [&[group.to_owned()], row.folders.as_slice()].concat();
                format!("{}: {}{under}", place.join("/"), row.title)
            })
            .collect()
    }

    fn branch_of(row: &StatedRow) -> Option<(&str, Option<&str>)> {
        row.attachments.iter().find_map(|it| match it {
            Attachment::Branch { change, base } => Some((
                change.branch.as_str(),
                base.as_ref().map(BranchName::as_str),
            )),
            _ => None,
        })
    }

    #[test]
    fn with_no_project_and_with_an_empty_one_the_rows_are_the_checkouts() {
        let checkouts = || vec![of_widgets("main"), of_widgets("0.19/login")];
        let sessions = [session("one", "0.19/login", Some("main"))];

        for tree in [Tree::default(), platform(vec![], vec![])] {
            let (before, with) = before_and_with(checkouts(), &sessions, &tree);
            assert_eq!(with, before);
        }
    }

    #[test]
    fn a_worktree_that_is_adopted_keeps_the_name_of_its_row_and_all_that_is_attached_to_it() {
        let checkouts = || vec![of_widgets("0.19/login")];
        let sessions = [session("one", "0.19/login", None)];
        let not_adopted = platform(vec![], vec![discovered("0.19/login")]);
        let adopted = platform(vec![listed(workspace("0.19/login"))], vec![]);

        let (before, found) = before_and_with(checkouts(), &sessions, &not_adopted);
        let after = with(checkouts(), &sessions, &adopted);

        assert_eq!(outline(&after), ["platform/0.19: login"]);
        assert_eq!(
            after[0].full_title.as_deref(),
            Some("platform/0.19/login"),
            "its address"
        );
        assert_eq!(found[0].adoption, Some(Adoption::NotAdopted));
        assert_eq!(after[0].adoption, None);
        let found_but_for_that = StatedRow {
            adoption: None,
            ..found[0].clone()
        };
        assert_eq!(
            [found_but_for_that],
            after[..],
            "it was in its folder before it was adopted"
        );
        assert_eq!(after.len(), before.len());
        assert_eq!(after[0].id, before[0].id);
        assert_eq!(after[0].attachments, before[0].attachments);
        assert_eq!(after[0].head, before[0].head);
        assert!(after[0].head.is_some());
    }

    #[test]
    fn a_child_from_another_folder_is_stated_with_its_own_folder() {
        let tree = platform(
            vec![
                listed(workspace("0.19/login")),
                listed(started_from("0.19/login", workspace("0.19/form"))),
                listed(started_from("0.19/login", workspace("0.20/spike"))),
            ],
            vec![],
        );

        let rows = with(vec![], &[], &tree);

        assert_eq!(
            outline(&rows),
            [
                "platform/0.19: login",
                "platform/0.19: form < login",
                "platform/0.20: spike < login",
            ]
        );
        assert_eq!(rows[2].full_title.as_deref(), Some("platform/0.20/spike"));
    }

    #[test]
    fn a_kept_parent_comes_before_the_session_that_started_one_and_no_row_is_under_itself() {
        let tree = platform(
            vec![
                listed(workspace("login")),
                listed(started_from("login", workspace("form"))),
                listed(workspace("spike")),
            ],
            vec![],
        );
        let sessions = [
            session("in-login", "login", Some("form")),
            session("in-form", "form", Some("spike")),
            session("in-spike", "spike", Some("login/src")),
        ];

        let rows = with(vec![], &sessions, &tree);

        assert_eq!(
            outline(&rows),
            [
                "platform: login",
                "platform: form < login",
                "platform: spike < login",
            ]
        );
    }

    #[test]
    fn an_archived_workspace_has_no_row_and_its_child_is_where_it_would_be_without_it() {
        let archived = Workspace {
            archived_at: Some(nine()),
            ..workspace("0.19/login")
        };
        let child = || listed(started_from("0.19/login", workspace("0.19/form")));
        let tree = platform(
            vec![listed(archived), child(), listed(workspace("main"))],
            vec![],
        );

        assert_eq!(
            outline(&with(vec![], &[], &tree)),
            ["platform: main", "platform/0.19: form"]
        );
        let sessions = [
            session("in-main", "main", None),
            session("in-form", "0.19/form", Some("main")),
        ];
        assert_eq!(
            outline(&with(vec![], &sessions, &tree)),
            ["platform: main", "platform/0.19: form < main"]
        );
    }

    #[test]
    fn the_checkout_of_a_workspace_that_was_archived_or_removed_does_not_come_back() {
        let archived = || Workspace {
            archived_at: Some(nine()),
            ..workspace("0.19/login")
        };
        let left = || vec![of_widgets("0.19/login"), of_widgets("elsewhere")];
        let titles = |rows: Vec<StatedRow>| -> Vec<String> {
            rows.into_iter().map(|row| row.title).collect()
        };

        let last_one_archived = platform(vec![listed(archived())], vec![]);
        assert_eq!(titles(with(left(), &[], &last_one_archived)), ["elsewhere"]);

        let made_there_since = platform(vec![listed(archived())], vec![discovered("0.19/login")]);
        assert_eq!(
            outline(&with(left(), &[], &made_there_since))[0],
            "platform/0.19: login",
            "it is somebody's"
        );
    }

    #[test]
    fn a_checkout_that_is_not_there_has_a_row_only_without_a_project() {
        let nothing = (HashMap::new(), HashMap::new());
        let known = Known {
            checkouts: &HashMap::new(),
            sessions: &[],
            repositories: &nothing.0,
            heads: &nothing.1,
            alive: &AliveTerminals::new(),
        };
        let rows = vec![outside(&of_widgets("gone"), &known)];

        let without = with_workspaces(rows.clone(), &known, &Tree::default());
        let with_a_project = with_workspaces(rows.clone(), &known, &platform(vec![], vec![]));

        assert_eq!(without, rows);
        assert_eq!(with_a_project, []);
    }

    #[test]
    fn a_workspace_of_several_repositories_has_a_row_under_it_for_each_with_its_own_branch() {
        let links = Workspace {
            repositories: vec![
                touched(GIZMOS, &["fix/links"], None),
                touched(WIDGETS, &["fix/links"], Some("release")),
            ],
            layout: Layout::HoldsWorktrees,
            ..workspace("0.19/links")
        };
        let checkouts = vec![
            checkout(at("0.19/links/gizmos"), GIZMOS, "fix/links"),
            checkout(at("0.19/links/widgets"), WIDGETS, "fix/links"),
        ];
        let sessions = [session("one", "0.19/links", None)];

        let rows = with(checkouts, &sessions, &platform(vec![listed(links)], vec![]));

        assert_eq!(
            outline(&rows),
            [
                "platform/0.19: links",
                "platform/0.19/links: gizmos < links",
                "platform/0.19/links: widgets < links",
            ]
        );
        assert_eq!(branch_of(&rows[0]), None);
        assert_eq!(
            rows[0].attachments.len(),
            2,
            "its directory and its session"
        );
        assert_eq!(rows[0].started_at, Some(nine()));
        assert_eq!(branch_of(&rows[1]), Some(("fix/links", None)));
        assert_eq!(branch_of(&rows[2]), Some(("fix/links", Some("release"))));
        assert_eq!(rows[2].id, row_id(&at("0.19/links/widgets")));
        assert!(rows[1].head.is_some() && rows[2].head.is_some());
        assert_eq!(
            rows[2].full_title.as_deref(),
            Some("platform/0.19/links/widgets")
        );
    }

    #[test]
    fn a_workspace_with_one_worktree_in_its_directory_has_a_row_under_it_for_its_repository() {
        let links = Workspace {
            layout: Layout::HoldsWorktrees,
            ..workspace("links")
        };
        let checkouts = vec![checkout(at("links/widgets"), WIDGETS, "links")];

        let rows = with(checkouts, &[], &platform(vec![listed(links)], vec![]));

        assert_eq!(
            outline(&rows),
            ["platform: links", "platform/links: widgets < links"]
        );
        assert_eq!(rows[0].id, row_id(&at("links")));
        assert_eq!(branch_of(&rows[0]), None);
        assert_eq!(branch_of(&rows[1]), Some(("links", None)));
    }

    #[test]
    fn a_workspace_whose_checkout_is_not_known_has_the_branch_of_its_record_and_no_head() {
        let stacked = Workspace {
            repositories: vec![touched(WIDGETS, &["login", "form"], Some("release"))],
            ..workspace("login")
        };
        let tree = platform(vec![listed(stacked)], vec![]);

        let unknown = with(vec![], &[], &tree);
        let on_the_lowest = with(vec![of_widgets("login")], &[], &tree);

        assert_eq!(branch_of(&unknown[0]), Some(("form", Some("login"))));
        assert_eq!(unknown[0].head, None);
        assert_eq!(
            branch_of(&on_the_lowest[0]),
            Some(("login", Some("release"))),
            "the branch that is checked out, on the base of the record"
        );
        assert_eq!(on_the_lowest[0].id, unknown[0].id);
    }

    #[test]
    fn a_workspace_that_is_not_finished_says_so() {
        let making = |not_finished: Option<&str>| ListedWorkspace {
            not_finished: not_finished.map(str::to_owned),
            ..listed(Workspace {
                unfinished: Some(Unfinished::Making),
                ..workspace("login")
            })
        };
        let badges = |listed| {
            let rows = with(vec![], &[], &platform(vec![listed], vec![]));
            rows[0].badges.clone()
        };

        assert_eq!(badges(listed(workspace("login"))), Vec::<String>::new());
        assert_eq!(badges(making(None)), ["being made"]);
        assert_eq!(badges(making(Some("no space left"))), ["not finished"]);
    }

    #[test]
    fn a_workspace_says_what_can_join_it_and_which_repository_does() {
        let joining = |not_finished: Option<&str>| ListedWorkspace {
            not_finished: not_finished.map(str::to_owned),
            can_join: vec![GIZMOS.parse().unwrap()],
            ..listed(Workspace {
                layout: Layout::HoldsWorktrees,
                repositories: vec![
                    touched(WIDGETS, &["login"], None),
                    touched(GIZMOS, &["login"], None),
                ],
                unfinished: Some(Unfinished::Adding {
                    repository: GIZMOS.parse().unwrap(),
                }),
                ..workspace("login")
            })
        };
        let rows = |listed| with(vec![], &[], &platform(vec![listed], vec![]));
        let badges = |listed| -> Vec<Vec<String>> {
            let rows = rows(listed).into_iter();
            rows.map(|row| row.badges).collect()
        };

        let can_join: Vec<_> = rows(joining(None))
            .into_iter()
            .map(|it| it.can_join)
            .collect();
        assert_eq!(can_join, [vec![GIZMOS.parse().unwrap()], vec![], vec![]]);
        assert_eq!(
            badges(joining(None)),
            [vec!["a repository joins"], vec![], vec!["being made"]]
        );
        assert_eq!(
            badges(joining(Some("no space left"))),
            [vec!["not finished"], vec![], vec!["not finished"]]
        );
    }

    #[test]
    fn a_checkout_of_somebody_else_keeps_its_row_where_a_workspace_was_to_be() {
        let in_the_way = ListedWorkspace {
            of_others: vec![at("login")],
            ..listed(workspace("login"))
        };
        let tree = platform(vec![in_the_way], vec![]);
        let checkouts = vec![checkout(at("login"), GIZMOS, "theirs")];
        let sessions = [session("one", "login", None)];

        let (before, rows) = before_and_with(checkouts, &sessions, &tree);

        assert_eq!(rows[0].id, RowId::new("workspace:platform/login"));
        assert_eq!(branch_of(&rows[0]), Some(("login", None)));
        assert_eq!(rows[0].attachments.len(), 1, "it has no directory here");
        assert_eq!(rows[1..], before, "with the session that runs there");
    }

    #[test]
    fn only_a_worktree_that_a_project_discovered_is_said_to_be_not_adopted() {
        let tree = platform(
            vec![listed(workspace("main"))],
            vec![discovered("main/nested"), discovered("0.19/login")],
        );
        let outside = PathBuf::from("/elsewhere/widgets");
        let checkouts = vec![
            of_widgets("main"),
            of_widgets("main/nested"),
            of_widgets("0.19/login"),
            checkout(outside.clone(), WIDGETS, "outside"),
        ];

        let rows = with(checkouts, &[], &tree);

        let not_adopted: Vec<PathBuf> = rows
            .iter()
            .filter(|row| row.adoption == Some(Adoption::NotAdopted))
            .filter_map(path_of)
            .collect();
        assert_eq!(not_adopted, [at("0.19/login"), at("main/nested")]);
        assert!(
            rows.iter()
                .any(|row| path_of(row).as_ref() == Some(&outside))
        );
    }

    #[test]
    fn where_the_tree_and_the_overview_meet_no_row_is_there_twice_and_none_is_lost() {
        let checkouts = vec![
            of_widgets("main"),
            of_widgets("0.19/login"),
            of_widgets("0.19/new"),
            checkout("/elsewhere/widgets".into(), WIDGETS, "outside"),
        ];
        let sessions = [
            session("one", "0.19/login", Some("main")),
            session("two", "main", None),
        ];
        let tree = platform(
            vec![listed(workspace("main"))],
            vec![discovered("0.19/login")],
        );

        let (of_the_overview, with_both) = before_and_with(checkouts, &sessions, &tree);
        let known_to_the_tree_alone = |rows: Vec<StatedRow>| {
            let of_the_project = rows.into_iter().filter(|row| {
                let title = row.group.as_ref().and_then(|group| group.title.as_deref());
                title == Some("platform")
            });
            outline(&of_the_project.collect::<Vec<_>>())
        };

        assert_eq!(
            outline(&with_both),
            [
                "platform: main",
                "platform/0.19: login < main",
                "/work/platform/0.19: new",
                "/elsewhere: widgets",
            ],
            "the search has not found `new` yet"
        );
        let mut names: Vec<&RowId> = with_both.iter().map(|row| &row.id).collect();
        let mut before: Vec<&RowId> = of_the_overview.iter().map(|row| &row.id).collect();
        names.sort_unstable();
        before.sort_unstable();
        assert_eq!(names, before);
        assert_eq!(
            known_to_the_tree_alone(with_both),
            ["platform: main", "platform/0.19: login < main"]
        );
    }

    #[test]
    fn a_checkout_inside_a_workspace_is_a_row_beside_it_that_says_where_it_is() {
        let of_the_clone = Workspace {
            directory: WorkspaceDir::new(Path::new("")).unwrap(),
            ..workspace("root")
        };
        let tree = platform(
            vec![listed(of_the_clone), listed(workspace("0.19/main"))],
            vec![discovered("0.19/main/nested"), discovered("0.19/other")],
        );
        let checkouts = vec![of_widgets("0.19/main/nested"), of_widgets("0.19/other")];

        assert_eq!(
            outline(&with(checkouts, &[], &tree)),
            [
                "platform: root",
                "platform/0.19: main",
                "platform/0.19: main/nested",
                "platform/0.19: other",
            ]
        );
    }

    #[test]
    fn a_session_is_attached_once_where_its_place_is() {
        let placed = LivingSession {
            workspace: Some("platform/login".parse().unwrap()),
            ..session("placed", "elsewhere", None)
        };
        let tree = platform(vec![listed(workspace("login"))], vec![]);
        let sessions = [placed, session("by-path", "login", None)];

        let rows = with(vec![of_widgets("elsewhere")], &sessions, &tree);

        let attached: Vec<Vec<&str>> = rows
            .iter()
            .map(|row| {
                let sessions = row.attachments.iter().filter_map(|it| match it {
                    Attachment::Session { name, .. } => Some(name.as_str()),
                    _ => None,
                });
                sessions.collect()
            })
            .collect();
        assert_eq!(attached, [vec!["placed", "by-path"], vec![]]);
    }
}
