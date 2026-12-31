//! What the hub of a project keeps of a workspace.

use std::fmt;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use kibernetika_apimachinery::{Finalizer, ObjectMeta};
use komrade_kernel::{BranchName, MachineName, Repository, WorkspaceAddress};

use crate::contracts::IfWorkIsLost;
use crate::title::WorkspaceTitle;
use crate::workspaces::End;

/// One directory on one machine for one piece of work.
///
/// Which branch is checked out in it is found, and never kept.
///
/// Only its own methods change it. What it is made of is read through [`parts`](Self::parts).
#[ddd::aggregate]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    parts: WorkspaceParts,
}

/// Everything of a [`Workspace`], for whoever reads one or [makes one again](Workspace::from_parts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceParts {
    /// When its removal was asked for, and what is to be cleaned up before it is gone.
    pub metadata: ObjectMeta,
    /// Its identity: its project, its folders and its name. It never changes, and is never used again.
    pub address: WorkspaceAddress,
    /// When it was started or adopted, for good. It tells two workspaces apart that had one address: that of one which
    /// was not made after all can be another one's later. A clone that was forgotten with its project has it again when
    /// it is adopted again. None on one that was kept before this was.
    pub placed_at: Option<DateTime<Utc>>,
    /// The machine it is bound to, for good.
    pub machine: MachineName,
    /// Where it is on that machine, below the directory of its project there.
    pub directory: WorkspaceDir,
    /// What that directory is. It is decided when the workspace is made, and never changes.
    pub layout: Layout,
    /// What it is called in a list. It starts as its prompt, shortened, or as its name.
    pub title: WorkspaceTitle,
    /// What it was started with. None for an adopted one.
    pub prompt: Option<String>,
    /// What it asked for. [`machine`](Self::machine) is what it got.
    pub placement: Placement,
    /// The workspace it was started from, in the same project. None once that one is removed.
    pub parent: Option<WorkspaceAddress>,
    /// What its first session is started with, when it asks for one.
    pub first_session: Option<FirstSession>,
    /// The repositories it touches, none of them twice. None when its clone names no repository.
    pub repositories: Vec<WorkspaceRepository>,
    /// When it was archived: its worktrees go, and its branches and this record stay.
    pub archived_at: Option<DateTime<Utc>>,
    /// What its machine began and did not finish. None once its worktrees were all made, and once they were all
    /// removed: one that is missing then was not cut off, and one that is there then is somebody's.
    pub unfinished: Option<Unfinished>,
}

/// What a workspace is [started](Workspace::started) with. Each field is the one of that name in [`WorkspaceParts`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToStart {
    pub(crate) address: WorkspaceAddress,
    pub(crate) machine: MachineName,
    pub(crate) directory: WorkspaceDir,
    /// What its directory is when it touches one repository. That of several always holds their worktrees.
    pub(crate) layout: Layout,
    pub(crate) prompt: String,
    pub(crate) placement: Placement,
    pub(crate) parent: Option<WorkspaceAddress>,
    pub(crate) first_session: Option<FirstSession>,
    pub(crate) repositories: Vec<WorkspaceRepository>,
}

/// The worktree that a workspace [adopts](Workspace::adopted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToAdopt {
    pub(crate) address: WorkspaceAddress,
    /// Now, or what it was for a clone that comes back: it never went, so it is no other one.
    pub(crate) placed_at: Option<DateTime<Utc>>,
    /// The one it is on.
    pub(crate) machine: MachineName,
    pub(crate) directory: WorkspaceDir,
    /// None when its clone names none.
    pub(crate) repository: Option<WorkspaceRepository>,
}

/// Why a workspace cannot touch the repositories that it is to touch.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceError {
    #[error("the repository `{repository}` is in it twice")]
    RepositoryTwice { repository: Repository },
    /// The worktree of each is named after its repository.
    #[error("two of its repositories would have one directory, called `{name}`")]
    SameDirectory { name: String },
}

/// Why a repository cannot join a workspace.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum JoinError {
    #[error("the workspace is archived, or is being removed")]
    Ended,
    #[error("the directory of the workspace is a worktree itself")]
    IsWorktree,
    /// Its worktrees are being made, or another repository is joining it.
    #[error("the worktrees of the workspace are not all made yet")]
    Unfinished,
    #[error("{error}")]
    DoesNotFit { error: WorkspaceError },
}

/// What the directory of a workspace is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// The worktree of its one repository. An adopted worktree is one, whatever its project has.
    IsWorktree,
    /// The directory above a worktree for each of its repositories, also while it has one: another can join.
    HoldsWorktrees,
}

/// What a machine does to the worktrees of a workspace. It is kept before the first is touched, so that a daemon
/// which starts knows what was cut off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unfinished {
    /// They are being made.
    Making,
    /// The one of `repository`, which joins the workspace, is being made. The others are none of its business.
    Adding { repository: Repository },
    /// They are being removed, because the workspace is archived or removed.
    Ending {
        /// What was asked for the work in them that is nowhere else.
        if_work_is_lost: IfWorkIsLost,
    },
}

/// Where a workspace may run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Placement {
    /// Its hub picks a machine.
    #[default]
    Anywhere,
    Machine {
        machine: MachineName,
    },
}

/// What the first session of a workspace is started with.
///
/// Never an agent: the daemon starts one itself, once the workspace is made, and its message is kept nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstSession {
    /// My shell alone.
    Shell,
}

/// What holds a workspace back from being gone: its worktrees, which its machine removes.
pub const WORKTREES: &str = "komrade.io/worktrees";

impl Workspace {
    /// The workspace that somebody asked for. Its worktrees are being made, and it has no moment until it gets its
    /// [place](Self::place).
    ///
    /// # Errors
    ///
    /// [`WorkspaceError`] when it cannot touch those repositories together.
    pub(crate) fn started(with: ToStart) -> Result<Self, WorkspaceError> {
        let layout = match with.repositories.as_slice() {
            [] | [_] => with.layout,
            [_, _, ..] => Layout::HoldsWorktrees,
        };
        let title = WorkspaceTitle::of_prompt(&with.prompt)
            .unwrap_or_else(|| WorkspaceTitle::of_name(&with.address.name));
        Self::from_parts(WorkspaceParts {
            metadata: Self::with_worktrees(),
            address: with.address,
            placed_at: None,
            machine: with.machine,
            directory: with.directory,
            layout,
            title,
            prompt: Some(with.prompt),
            placement: with.placement,
            parent: with.parent,
            first_session: with.first_session,
            repositories: with.repositories,
            archived_at: None,
            unfinished: Some(Unfinished::Making),
        })
    }

    /// The workspace that a worktree becomes which is there already. One repository always fits, so nothing is refused.
    pub(crate) fn adopted(worktree: ToAdopt) -> Self {
        let parts = WorkspaceParts {
            metadata: Self::with_worktrees(),
            title: WorkspaceTitle::of_name(&worktree.address.name),
            address: worktree.address,
            placed_at: worktree.placed_at,
            machine: worktree.machine.clone(),
            directory: worktree.directory,
            layout: Layout::IsWorktree,
            prompt: None,
            placement: Placement::Machine {
                machine: worktree.machine,
            },
            parent: None,
            first_session: None,
            repositories: worktree.repository.into_iter().collect(),
            archived_at: None,
            unfinished: None,
        };
        Self { parts }
    }

    /// The workspace again, from what a store kept of it.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError`] when what was kept breaks an invariant of a workspace.
    pub fn from_parts(parts: WorkspaceParts) -> Result<Self, WorkspaceError> {
        let touched: Vec<_> = parts.repositories.iter().map(|it| &it.repository).collect();
        fit_together(&touched)?;
        Ok(Self { parts })
    }

    /// Everything of it, to be read.
    pub fn parts(&self) -> &WorkspaceParts {
        &self.parts
    }

    /// Everything of it, for whoever is done with the workspace and goes on with one of its parts.
    pub fn into_parts(self) -> WorkspaceParts {
        self.parts
    }

    /// The metadata of a workspace that has worktrees.
    pub fn with_worktrees() -> ObjectMeta {
        let mut metadata = ObjectMeta::default();
        metadata.add_finalizer(Finalizer::new(WORKTREES));
        metadata
    }

    /// Where its worktrees are on a machine on which its project is at `project`: its directory itself, or one in
    /// it for each repository, as its layout says.
    pub fn worktrees(&self, project: &Path) -> Vec<PathBuf> {
        let directory = self.parts.directory.below(project);
        if !self.has_directory_above() {
            return vec![directory];
        }
        self.parts
            .repositories
            .iter()
            .map(|touched| directory.join(touched.repository.name()))
            .collect()
    }

    /// Whether `repository` can join it now, as far as the workspace itself can say.
    ///
    /// # Errors
    ///
    /// [`JoinError`] with why not. What holds for every repository is said first.
    pub(crate) fn can_join(&self, repository: &Repository) -> Result<(), JoinError> {
        if self.is_ending() || !self.may_have_worktrees() {
            return Err(JoinError::Ended);
        }
        if !self.has_directory_above() {
            return Err(JoinError::IsWorktree);
        }
        if self.parts.unfinished.is_some() {
            return Err(JoinError::Unfinished);
        }
        let mut touched = self.parts.repositories.iter();
        touched
            .try_for_each(|it| fits_beside(&it.repository, repository))
            .map_err(|error| JoinError::DoesNotFit { error })
    }

    /// The repository that is joining it, whose worktree is not made yet.
    pub(crate) fn joining(&self) -> Option<&Repository> {
        match &self.parts.unfinished {
            Some(Unfinished::Adding { repository })
                if !self.is_ending() && self.has_directory_above() =>
            {
                Some(repository)
            }
            Some(Unfinished::Adding { .. } | Unfinished::Making | Unfinished::Ending { .. })
            | None => None,
        }
    }

    /// It got its place `at` that moment. One that has a moment keeps it: it tells the workspace from the next one there.
    pub(crate) fn place(&mut self, at: DateTime<Utc>) {
        self.parts.placed_at.get_or_insert(at);
    }

    /// `joins` is a repository of it from now on, and its worktree is being made.
    ///
    /// # Errors
    ///
    /// [`JoinError`] when it [cannot join](Self::can_join), and then nothing changed.
    pub(crate) fn add(&mut self, joins: WorkspaceRepository) -> Result<(), JoinError> {
        self.can_join(&joins.repository)?;
        self.parts.unfinished = Some(Unfinished::Adding {
            repository: joins.repository.clone(),
        });
        self.parts.repositories.push(joins);
        Ok(())
    }

    /// The worktree of `repository`, which was joining, was not made, and nothing of it is left. Nothing changes when it
    /// is not joining: then it has a worktree, or its workspace is ending.
    pub(crate) fn leave_out(&mut self, repository: &Repository) {
        let joins = Unfinished::Adding {
            repository: repository.clone(),
        };
        if self.parts.unfinished == Some(joins) {
            self.parts.unfinished = None;
            self.parts
                .repositories
                .retain(|it| it.repository != *repository);
        }
    }

    /// Every worktree that was being made is there. One that is ending still ends.
    pub(crate) fn worktrees_made(&mut self) {
        match self.parts.unfinished {
            Some(Unfinished::Making | Unfinished::Adding { .. }) => self.parts.unfinished = None,
            Some(Unfinished::Ending { .. }) | None => {}
        }
    }

    pub(crate) fn rename(&mut self, title: WorkspaceTitle) {
        self.parts.title = title;
    }

    /// The workspace that it was started from is removed.
    pub(crate) fn parent_removed(&mut self) {
        self.parts.parent = None;
    }

    /// It is archived or removed, as `how` says, before anything of it goes. Of an end that is tried again, the first
    /// moment stays.
    pub(crate) fn end(&mut self, how: End, if_work_is_lost: IfWorkIsLost, now: DateTime<Utc>) {
        if self.may_have_worktrees() {
            self.parts.unfinished = Some(Unfinished::Ending { if_work_is_lost });
        }
        match how {
            End::Archive => {
                self.parts.archived_at.get_or_insert(now);
            }
            End::Remove => self.parts.metadata.delete(now),
        }
    }

    /// Its worktrees went, as it ends.
    pub(crate) fn worktrees_removed(&mut self, how: End) {
        match how {
            End::Archive => self.parts.unfinished = None,
            End::Remove => self
                .parts
                .metadata
                .remove_finalizer(&Finalizer::new(WORKTREES)),
        }
    }

    /// Whether its end was cut off, and may lose its work when it goes on.
    pub(crate) fn may_lose_work(&self) -> bool {
        let lose_it = Unfinished::Ending {
            if_work_is_lost: IfWorkIsLost::LoseIt,
        };
        self.parts.unfinished == Some(lose_it)
    }

    /// The same, whose work may not be lost: agreeing to that counts for one try.
    pub(crate) fn losing_no_more(mut self) -> Self {
        if self.may_lose_work() {
            self.parts.unfinished = Some(Unfinished::Ending {
                if_work_is_lost: IfWorkIsLost::Refuse,
            });
        }
        self
    }

    /// The same, whose end stands again where it stood `before`. What else changed since stays, such as its title. Nothing
    /// changes when `before` is of another workspace, also when that one had this address.
    pub(crate) fn with_end_of(self, before: &Self) -> Self {
        let this = (&self.parts.address, self.parts.placed_at);
        if this != (&before.parts.address, before.parts.placed_at) {
            return self;
        }
        Self {
            parts: WorkspaceParts {
                metadata: before.parts.metadata.clone(),
                archived_at: before.parts.archived_at,
                unfinished: before.parts.unfinished.clone(),
                ..self.parts
            },
        }
    }

    /// Whether its worktrees are to go, and that was not finished.
    pub fn is_ending(&self) -> bool {
        self.parts.metadata.is_deleted()
            || matches!(self.parts.unfinished, Some(Unfinished::Ending { .. }))
    }

    /// How it ends, when its worktrees are to go.
    pub fn how_it_ends(&self) -> Option<End> {
        if !self.is_ending() {
            None
        } else if self.parts.archived_at.is_some() && !self.parts.metadata.is_deleted() {
            Some(End::Archive)
        } else {
            Some(End::Remove)
        }
    }

    /// Whether there can be worktrees of it. Once it was archived there are none, and one that is made at their place
    /// since is somebody's.
    pub fn may_have_worktrees(&self) -> bool {
        self.parts.archived_at.is_none() || self.parts.unfinished.is_some()
    }

    /// The branches of `repository` that are its own: those of its stack. One that was archived has let go of them.
    pub fn branches_held(&self, repository: &Repository) -> &[BranchName] {
        let mut stacks = self.parts.repositories.iter();
        match stacks.find(|it| &it.repository == repository) {
            Some(stack) if self.may_have_worktrees() => &stack.branches,
            _ => &[],
        }
    }

    /// Whether `branch` of `repository` is [its own](Self::branches_held).
    pub fn holds(&self, repository: &Repository, branch: &BranchName) -> bool {
        self.branches_held(repository).contains(branch)
    }

    /// Whether its directory holds a worktree for each of its repositories, and is none itself.
    pub fn has_directory_above(&self) -> bool {
        self.parts.layout == Layout::HoldsWorktrees
    }
}

/// Whether one workspace can touch all of `repositories`: each once, and each with a directory of its own.
pub(crate) fn fit_together(repositories: &[&Repository]) -> Result<(), WorkspaceError> {
    for (index, one) in repositories.iter().enumerate() {
        for other in &repositories[index + 1..] {
            fits_beside(one, other)?;
        }
    }
    Ok(())
}

fn fits_beside(one: &Repository, other: &Repository) -> Result<(), WorkspaceError> {
    if one == other {
        let repository = one.clone();
        return Err(WorkspaceError::RepositoryTwice { repository });
    }
    // The file system may take two names for one that differ in case alone.
    if one.name().eq_ignore_ascii_case(other.name()) {
        let name = one.name().to_owned();
        return Err(WorkspaceError::SameDirectory { name });
    }
    Ok(())
}

/// A repository that a workspace touches, with the stack of branches that its worktree carries, the lowest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRepository {
    pub repository: Repository,
    pub branches: Vec<BranchName>,
    /// The branch that the lowest one was started from. None when that was the default branch, or is not known: the
    /// branch of an adopted worktree does not say.
    pub base: Option<BranchName>,
}

/// The directory of a workspace, from the directory of its project: `0.19/feat_authz`.
///
/// It is kept, because an adopted worktree stays where it is, and its name need not be the one of its directory.
/// It is empty for a workspace that is the directory of its project itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorkspaceDir(PathBuf);

/// What can be wrong with a [`WorkspaceDir`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceDirError {
    #[error("the directory of a workspace is below the one of its project: `{text}`")]
    NotBelow { text: String },
}

impl WorkspaceDir {
    /// # Errors
    ///
    /// [`WorkspaceDirError`] when `path` is absolute, or has a `.` at its start or a `..` in it.
    pub fn new(path: &Path) -> Result<Self, WorkspaceDirError> {
        if path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            Ok(Self(path.components().collect()))
        } else {
            Err(WorkspaceDirError::NotBelow {
                text: path.display().to_string(),
            })
        }
    }

    /// Where a workspace that is started at `address` is: its folders are directories. An adopted one may be
    /// somewhere else.
    pub(crate) fn proposed(address: &WorkspaceAddress) -> Self {
        let folders = address.folders.iter().map(ToString::to_string);
        Self(folders.chain([address.name.to_string()]).collect())
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// Where it is on a machine on which its project is at `project`.
    pub fn below(&self, project: &Path) -> PathBuf {
        // Joining nothing would add a slash at the end.
        if self.0.as_os_str().is_empty() {
            project.to_path_buf()
        } else {
            project.join(&self.0)
        }
    }
}

impl fmt::Display for WorkspaceDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATFORM: &str = "github.com/acme/platform";
    const DOCS: &str = "github.com/acme/docs";
    const WIDGETS: &str = "github.com/acme/widgets";

    fn on(repository: &str) -> WorkspaceRepository {
        WorkspaceRepository {
            repository: repository.parse().expect("a repository"),
            branches: vec!["fix/links".parse().expect("a branch")],
            base: None,
        }
    }

    /// `kp/fix-links` on `repositories`, whose worktrees are being made.
    fn started(layout: Layout, repositories: &[&str]) -> Result<Workspace, WorkspaceError> {
        Workspace::started(ToStart {
            address: "kp/fix-links".parse().expect("an address"),
            machine: "laptop".parse().expect("a machine name"),
            directory: WorkspaceDir::new(Path::new("fix-links")).expect("a directory"),
            layout,
            prompt: "fix links".into(),
            placement: Placement::Anywhere,
            parent: None,
            first_session: None,
            repositories: repositories.iter().copied().map(on).collect(),
        })
    }

    /// `kp/fix-links` on the platform, whose worktree is there.
    fn made(layout: Layout) -> Workspace {
        let mut workspace = started(layout, &[PLATFORM]).expect("a workspace");
        workspace.worktrees_made();
        workspace
    }

    /// `workspace` once it is to end, before anything of it went.
    fn ends(mut workspace: Workspace, how: End) -> Workspace {
        workspace.end(how, IfWorkIsLost::Refuse, DateTime::UNIX_EPOCH);
        workspace
    }

    #[test]
    fn a_workspace_does_not_start_on_two_repositories_that_would_have_one_directory() {
        let both = started(Layout::HoldsWorktrees, &[PLATFORM, DOCS]);
        let refused = started(
            Layout::HoldsWorktrees,
            &[PLATFORM, "github.com/tom/Platform"],
        );

        let parts = both.expect("started").into_parts();
        assert_eq!(parts.unfinished, Some(Unfinished::Making));
        assert_eq!(parts.placed_at, None, "it has no place yet");
        let name = "platform".to_owned();
        assert_eq!(refused, Err(WorkspaceError::SameDirectory { name }));
    }

    #[test]
    fn a_workspace_that_ends_still_ends_when_its_worktrees_were_made() {
        let mut joined = made(Layout::HoldsWorktrees);
        joined.add(on(DOCS)).expect("the docs join");

        for how in [End::Archive, End::Remove] {
            let ending = ends(joined.clone(), how);
            let mut workspace = ending.clone();
            workspace.worktrees_made();
            assert_eq!(workspace, ending, "{how:?}");
        }
        joined.worktrees_made();
        assert_eq!(joined.parts().unfinished, None);
    }

    #[test]
    fn only_the_repository_that_is_joining_is_left_out() {
        let docs: Repository = DOCS.parse().expect("a repository");
        let before = made(Layout::HoldsWorktrees);
        let mut joining = before.clone();
        joining.add(on(DOCS)).expect("the docs join");
        let mut joined = joining.clone();
        joined.worktrees_made();

        for (what, stays, repository) in [
            ("ending", ends(joining.clone(), End::Archive), &docs),
            ("joined", joined, &docs),
            ("another one", joining.clone(), &on(PLATFORM).repository),
        ] {
            let mut workspace = stays.clone();
            workspace.leave_out(repository);
            assert_eq!(workspace, stays, "{what}");
        }
        joining.leave_out(&docs);
        assert_eq!(joining, before);
    }

    #[test]
    fn only_the_end_of_the_same_workspace_is_taken_back() {
        let before = made(Layout::HoldsWorktrees);
        let mut renamed = ends(before.clone(), End::Remove);
        renamed.rename(WorkspaceTitle::new("Links").expect("a title"));
        let mut at_another_address = renamed.clone();
        at_another_address.parts.address.name = "links".parse().expect("a name");
        let mut the_next_one_there = renamed.clone();
        the_next_one_there.place(DateTime::UNIX_EPOCH);

        for other in [at_another_address, the_next_one_there] {
            assert_eq!(other.clone().with_end_of(&before), other);
        }
        let stays = renamed.with_end_of(&before).into_parts();
        assert_eq!(stays.metadata, before.parts().metadata);
        assert_eq!(stays.unfinished, None);
        assert_eq!(stays.title.as_str(), "Links", "it keeps its title");
    }

    #[test]
    fn a_workspace_gets_its_place_once() {
        let mut workspace = started(Layout::IsWorktree, &[PLATFORM]).expect("a workspace");
        let first = DateTime::UNIX_EPOCH;

        workspace.place(first);
        workspace.place(first + chrono::TimeDelta::hours(1));

        assert_eq!(workspace.parts().placed_at, Some(first));
    }

    #[test]
    fn a_workspace_that_starts_on_several_repositories_is_no_worktree_itself() {
        let layout_on = |repositories: &[&str]| {
            let workspace = started(Layout::IsWorktree, repositories);
            workspace.expect("a workspace").into_parts().layout
        };

        assert_eq!(layout_on(&[PLATFORM]), Layout::IsWorktree);
        assert_eq!(layout_on(&[PLATFORM, DOCS]), Layout::HoldsWorktrees);
    }

    #[test]
    fn a_repository_joins_only_a_workspace_that_has_a_place_for_it_and_nothing_else_to_finish() {
        let holds = Layout::HoldsWorktrees;
        let mut archived = ends(made(holds), End::Archive);
        archived.worktrees_removed(End::Archive);
        let mut docs_join = made(holds);
        docs_join.add(on(DOCS)).expect("the docs join");
        let making = started(holds, &[PLATFORM]).expect("a workspace");

        for (what, before, why) in [
            (
                "archiving",
                ends(made(holds), End::Archive),
                JoinError::Ended,
            ),
            ("removing", ends(made(holds), End::Remove), JoinError::Ended),
            ("archived", archived, JoinError::Ended),
            (
                "a worktree itself",
                made(Layout::IsWorktree),
                JoinError::IsWorktree,
            ),
            ("being made", making, JoinError::Unfinished),
            ("joined by another one", docs_join, JoinError::Unfinished),
        ] {
            let mut workspace = before.clone();
            assert_eq!(workspace.add(on(WIDGETS)), Err(why), "{what}");
            assert_eq!(workspace, before, "{what}: nothing changed");
        }
    }

    #[test]
    fn the_directory_of_a_workspace_is_below_the_one_of_its_project() {
        let authz = WorkspaceDir::new(Path::new("0.19/feat_authz")).expect("a directory");
        let itself = WorkspaceDir::new(Path::new("")).expect("a directory");

        assert_eq!(
            authz.below(Path::new("/git/kp")),
            Path::new("/git/kp/0.19/feat_authz")
        );
        assert_eq!(
            itself.below(Path::new("/git/kp")).as_os_str(),
            "/git/kp",
            "no slash at the end"
        );
        for path in ["/git/kp", "../kp", "0.19/../../x"] {
            assert_eq!(
                WorkspaceDir::new(Path::new(path)),
                Err(WorkspaceDirError::NotBelow { text: path.into() })
            );
        }
    }
}
