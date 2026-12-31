//! What workspaces need from outside: a store, the worktrees of this machine, and the end of what runs in one.
//!
//! The core calls none of it: it says what to do in its outputs, and the edge does it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_kernel::{
    AskedBy, BranchName, ProjectName, RemoteUrl, Repository, SessionId, WorkspaceAddress,
};

use crate::discovered::{FoundCheckouts, OutsideWorktree};
use crate::files::{TrackedFilesError, WorktreeIndex};
use crate::panes::PaneLayout;
use crate::workspace::{Workspace, WorkspaceDir};
use crate::workspaces::{CloneToRemove, WorktreeToRemove};

/// Where the hub of a project keeps its workspaces, each whole.
pub trait WorkspaceStore: Send + Sync {
    /// What was kept of `project`.
    ///
    /// # Errors
    ///
    /// [`WorkspaceStoreError`] when it cannot be read. One workspace that is none that this build reads is no error,
    /// and is [said](KeptWorkspaces::unreadable): one that was left out would have its name handed out again.
    fn load(
        &self,
        project: &ProjectName,
    ) -> impl Future<Output = Result<KeptWorkspaces, WorkspaceStoreError>> + Send;

    /// Keeps `workspace`, in place of what was kept under its address.
    fn save(
        &self,
        workspace: &Workspace,
    ) -> impl Future<Output = Result<(), WorkspaceStoreError>> + Send;

    /// Forgets the workspace at `address`, and keeps that its name was used.
    fn remove(
        &self,
        address: &WorkspaceAddress,
    ) -> impl Future<Output = Result<(), WorkspaceStoreError>> + Send;

    /// Forgets the workspace at `address` as though it was never kept, because it was not made: its name is free again.
    fn withdraw(
        &self,
        address: &WorkspaceAddress,
    ) -> impl Future<Output = Result<(), WorkspaceStoreError>> + Send;

    /// Forgets the workspace at `address` as [`remove`](Self::remove) does, and keeps that it was in `directory`, which
    /// stays and may have the name again. When that cannot be kept, only the name is.
    fn forget(
        &self,
        address: &WorkspaceAddress,
        clone: &ForgottenClone,
    ) -> impl Future<Output = Result<(), WorkspaceStoreError>> + Send;
}

/// What a store keeps of one project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeptWorkspaces {
    /// Its workspaces, by their addresses.
    pub workspaces: Vec<Workspace>,
    /// The addresses of those that were removed: none is handed out again.
    pub retired: BTreeSet<WorkspaceAddress>,
    /// Those among them whose directory stayed on this machine, and may be that workspace again.
    pub forgotten: BTreeMap<WorkspaceAddress, ForgottenClone>,
    /// Those whose records cannot be read.
    pub unreadable: Vec<UnreadableWorkspace>,
}

/// A clone whose workspace was forgotten with its project. Once it is adopted again, it is that workspace, so what names
/// it by its address and when it was placed still means it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgottenClone {
    pub directory: PathBuf,
    /// As in [`Workspace::placed_at`].
    pub placed_at: Option<DateTime<Utc>>,
}

/// A workspace whose record cannot be read. What it is called is known, and that it has the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableWorkspace {
    pub address: WorkspaceAddress,
    /// Its directory, when its record still says that.
    pub directory: Option<WorkspaceDir>,
    pub reason: String,
}

/// Why workspaces were not read or written where they are kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the workspaces could not be read or written where they are kept: {reason}")]
pub struct WorkspaceStoreError {
    pub reason: String,
}

/// Where the layouts of the panes are kept, each whole.
///
/// It has no way to remove one. A layout goes with the record of its workspace, in the same step of the
/// [`WorkspaceStore`] next to it, and with nothing else: [`remove`](WorkspaceStore::remove),
/// [`withdraw`](WorkspaceStore::withdraw) and [`forget`](WorkspaceStore::forget) take it along.
pub trait LayoutStore: Send + Sync {
    /// Every layout that was kept, of every project. One that this build cannot read is left out and logged, and stays
    /// where it is until its workspace has another.
    ///
    /// # Errors
    ///
    /// [`LayoutStoreError`] when none can be read.
    fn load(&self) -> impl Future<Output = Result<Vec<PaneLayout>, LayoutStoreError>> + Send;

    /// Keeps `layout`, in place of what was kept under its address. When no workspace is kept there, because it was
    /// removed meanwhile, it does nothing.
    fn save(
        &self,
        layout: &PaneLayout,
    ) -> impl Future<Output = Result<(), LayoutStoreError>> + Send;
}

/// Why layouts were not read or written where they are kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the layouts of the panes could not be read or written where they are kept: {reason}")]
pub struct LayoutStoreError {
    pub reason: String,
}

/// Every store of workspaces, as one trait: what the feature keeps in a daemon's archive.
pub trait WorkspaceStores: Send + Sync {
    type WorkspaceStore: WorkspaceStore;
    type LayoutStore: LayoutStore;

    fn workspaces(&self) -> &Self::WorkspaceStore;

    fn layouts(&self) -> &Self::LayoutStore;
}

/// The worktrees of this machine, as git has them.
pub trait Checkouts: Send + Sync {
    /// The index of one worktree.
    type Index: WorktreeIndex;

    /// Opens the index of the worktree at `path`, and watches it until what is returned is dropped.
    ///
    /// # Errors
    ///
    /// [`TrackedFilesError`] when no worktree is there, or its index cannot be watched.
    fn index(
        &self,
        path: &Path,
    ) -> impl Future<Output = Result<Self::Index, TrackedFilesError>> + Send;

    /// Every worktree in `directory`, itself among them: the main checkout of a clone, and each linked one. Next to
    /// them, the clones that have no checkout.
    ///
    /// It looks into no hidden directory, into no checkout and through no symbolic link, and lists what it cannot read
    /// as that. `projects` are the directories of projects in `directory`: one that is not there cannot be read.
    /// A worktree that git did not finish is listed as [half made](crate::WorktreeKind::HalfMade).
    fn find(
        &self,
        directory: &Path,
        projects: &[PathBuf],
    ) -> impl Future<Output = FoundCheckouts> + Send;

    /// What a new workspace in the directory `folder` cannot be called: the branches of each of `clones`, with where git
    /// has them checked out, and what is in `folder`, which need not be there. Those of `compare` are compared with the
    /// ones of `origin`.
    fn taken(
        &self,
        clones: &[PathBuf],
        folder: &Path,
        compare: &BTreeSet<BranchName>,
    ) -> impl Future<Output = Result<Taken, ReadTakenError>> + Send;

    /// Makes a clone of `url` at `path`, as the user's own git does but never asking for anything, and returns the
    /// branch it has checked out. A clone of the same repository that is there already is the one.
    ///
    /// What is at `path` is never half a clone, and nothing that was there changes.
    fn make_clone(
        &self,
        url: &RemoteUrl,
        path: &Path,
    ) -> impl Future<Output = Result<Option<BranchName>, MakeCloneError>> + Send;

    /// Fetches `branch`, and nothing else, from the `origin` of `clone`, as the user's own git does but never asking for
    /// anything. The branches of the clone itself do not change.
    fn fetch_branch(
        &self,
        clone: &Path,
        branch: &BranchName,
    ) -> impl Future<Output = Result<(), FetchBranchError>> + Send;

    /// Makes `worktree`, with the directories above it. It fetches nothing.
    ///
    /// Nothing at its path is overwritten, but for a half-made worktree that is [expected](AtPath::HalfMade) there:
    /// one of the same clone and branch, that no git works on, and with no file in it that git did not put there.
    ///
    /// # Errors
    ///
    /// Nothing is left of one that failed, neither the worktree nor a branch that was made for it, but where
    /// [`HalfMade`](MakeWorktreeError::HalfMade) says so.
    fn make(
        &self,
        worktree: &WorktreeToMake,
    ) -> impl Future<Output = Result<MadeWorktree, MakeWorktreeError>> + Send;

    /// Takes `worktree` back, which was just `made`, because another of its workspace was not: the worktree goes, and
    /// its branch when that was made with it. `within` is the directory of its project.
    ///
    /// # Errors
    ///
    /// [`TakeBackError`] when any file is in the worktree that git did not check out, also one that git ignores, and
    /// when its branch moved on or is checked out elsewhere: that stays.
    fn take_back(
        &self,
        worktree: &WorktreeToMake,
        made: &MadeWorktree,
        within: &Path,
    ) -> impl Future<Output = Result<(), TakeBackError>> + Send;

    /// The work that would be lost with the worktree at `path`: none when nothing is there, or a directory that is
    /// no checkout.
    ///
    /// A symbolic link at `path`, or between it and `within`, the directory of its project, is an error: what it
    /// leads to is another worktree.
    ///
    /// `places` are those that a workspace names. One in `path` with something at it is [`nested`](WorkAt::nested), also
    /// without a `.git`, and one where nothing is any more is not.
    fn work_in(
        &self,
        path: &Path,
        within: &Path,
        places: &BTreeMap<PathBuf, WorkspaceAddress>,
    ) -> impl Future<Output = Result<WorkAt, ReadWorktreeError>> + Send;

    /// Removes the linked `worktree`, and leaves its branch in the clone. One that is not there is removed.
    ///
    /// A directory that is no checkout is somebody else's, and stays. A symbolic link is refused, as it is by
    /// [`work_in`](Self::work_in). So is a worktree that holds another repository or worktree than those it names, or
    /// the clone of a worktree elsewhere that it does not name, whatever `if_work_is_lost` says. Its commits are no work when the one that is checked out is
    /// [`merged_at`](WorktreeToRemove::merged_at). Both are looked at right before the first file goes.
    fn remove(
        &self,
        worktree: &WorktreeToRemove,
        within: &Path,
    ) -> impl Future<Output = Result<(), RemoveWorktreeError>> + Send;

    /// What would be lost with the whole clone at `path`: the work in its checkout, and the commits of every branch,
    /// stash and tag that are on no remote, also of a submodule that is not checked out. Its [`head`](WorkAt::head) is
    /// none, because no merge covers a whole clone.
    ///
    /// # Errors
    ///
    /// As [`work_in`](Self::work_in) says, and [`ReadWorktreeError::Stays`] when no clone is there.
    fn work_in_clone(
        &self,
        path: &Path,
        within: &Path,
        places: &BTreeMap<PathBuf, WorkspaceAddress>,
    ) -> impl Future<Output = Result<WorkAt, ReadWorktreeError>> + Send;

    /// Removes the whole `clone`, its `.git` with it. Its worktrees that are somewhere else keep their files.
    ///
    /// A linked worktree and a symbolic link are refused, and so is a clone with another repository in it, or a
    /// worktree elsewhere, than those it names. All of that and its work are looked at right before it goes, and it
    /// goes whole: when this is cut off, no half of it is left at its path. What could not be deleted after that is
    /// returned.
    fn remove_clone(
        &self,
        clone: &CloneToRemove,
        within: &Path,
    ) -> impl Future<Output = Result<Option<LeftBehind>, RemoveWorktreeError>> + Send;

    /// Where each of `paths` really is, with every symbolic link followed in the part of it that is there. One that is
    /// missing in what is returned is not known.
    fn resolve(
        &self,
        paths: &BTreeSet<PathBuf>,
    ) -> impl Future<Output = BTreeMap<PathBuf, PathBuf>> + Send;

    /// How many bytes each of the build directories of the worktree at `path` takes, by path: every `target` and `node_modules` in it
    /// that git ignores, at any depth, but for those in another repository, or with one in them. It walks each of them.
    fn measure_build_directories(
        &self,
        path: &Path,
    ) -> impl Future<Output = Result<Vec<BuildDirectory>, BuildDirectoriesError>> + Send;

    /// Removes those build directories. No symbolic link is followed.
    fn clean_build_directories(
        &self,
        path: &Path,
    ) -> impl Future<Output = Result<Cleaned, BuildDirectoriesError>> + Send;

    /// Removes `directory`, which held the worktrees of a workspace, when nothing is left in it. One that holds
    /// something else stays as it is, and what is returned says so, and why.
    fn remove_if_empty(&self, directory: &Path) -> impl Future<Output = Option<LeftBehind>> + Send;

    /// Whether something is at `path`. When that cannot be read, something is.
    fn is_there(&self, path: &Path) -> impl Future<Output = bool> + Send;
}

/// Why a branch was not fetched: what git said.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct FetchBranchError {
    pub reason: String,
}

/// The worktrees of this machine that are in no project: those of the projects configured in `[projects]`, and those of
/// the repositories that sessions live in.
///
/// It leaves with `[projects]`.
pub trait OutsideProjects: Send + Sync {
    /// Every one that is there now. It may name one that is in a project too.
    fn find(&self) -> impl Future<Output = Result<Vec<OutsideWorktree>, FindOutsideError>> + Send;
}

/// Why it is not known which worktrees are in no project. What was known of them stands.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the worktrees in no project are not known: {reason}")]
pub struct FindOutsideError {
    pub reason: String,
}

/// One build directory of a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildDirectory {
    /// Below the worktree: `api/target`.
    pub path: PathBuf,
    pub bytes: u64,
}

/// Where a workspace is on this machine, and what is its own there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Premises {
    /// None once it was archived, and when somebody else's checkout is there.
    pub directory: Option<PathBuf>,
    /// Its worktrees, as far as they are not known to be gone.
    pub worktrees: Vec<PathBuf>,
    /// The checkouts at its places that are somebody else's.
    pub of_others: Vec<PathBuf>,
}

/// What runs in the workspaces of this machine.
pub trait Occupants: Send + Sync {
    /// What komrade runs in `directory` is part of `workspace` from now on, and that is kept: a worktree that was
    /// adopted does not go any more with what ran in it.
    ///
    /// # Errors
    ///
    /// [`EnrollError`] when it was not kept yet. Whoever fills this tries it again by themselves.
    fn enroll(
        &self,
        workspace: &WorkspaceAddress,
        directory: &Path,
    ) -> impl Future<Output = Result<(), EnrollError>> + Send;

    /// Ends everything that komrade runs in `workspace`. When nothing runs there, that is done.
    ///
    /// Nothing ends while something is there that `may_end` leaves out: a session may have started, or its agent begun
    /// to work, since [`of_workspace`](Self::of_workspace) said what runs there.
    ///
    /// The worktrees of `premises` go next. What runs in a checkout of somebody else is no part of the workspace, and
    /// neither is a terminal that I started there by hand: they go on.
    ///
    /// What `caller` is in ends last, and whoever looks at it goes to the lobby right before that: they hear what holds
    /// back any other.
    ///
    /// Whoever asks may stop waiting. What was being ended by then may still end, and nothing more is begun.
    ///
    /// # Errors
    ///
    /// [`VacateError`] when something may still run there. It says whether anything ended before that.
    fn vacate(
        &self,
        asked_by: &AskedBy,
        workspace: &WorkspaceAddress,
        premises: &Premises,
        may_end: &MayEnd,
        caller: Option<&Caller>,
    ) -> impl Future<Output = Result<(), VacateError>> + Send;

    /// What is part of `workspace`, each with what its agent does: what [`vacate`](Self::vacate) ends with the same
    /// `premises`. Nothing ends.
    ///
    /// # Errors
    ///
    /// [`ReadOccupantsError`] when that is not known.
    fn of_workspace(
        &self,
        workspace: &WorkspaceAddress,
        premises: &Premises,
    ) -> impl Future<Output = Result<BTreeMap<Occupant, AgentIs>, ReadOccupantsError>> + Send;

    /// What komrade runs in `directory`, or in one in it, whether it is part of a workspace or not. Nothing ends.
    ///
    /// # Errors
    ///
    /// [`ReadOccupantsError`] when that is not known.
    fn within(
        &self,
        directory: &Path,
    ) -> impl Future<Output = Result<BTreeSet<Occupant>, ReadOccupantsError>> + Send;

    /// Ends each of `named` that komrade runs in `directory`, or in one in it, busy or not: the directory goes next.
    /// A terminal that I started there by hand goes on.
    ///
    /// # Errors
    ///
    /// [`EndOccupantsError`] when something komrade runs there is not among `named`, and then nothing ended, or when
    /// something may still run there. What ended before that has ended.
    fn end(
        &self,
        asked_by: &AskedBy,
        directory: &Path,
        named: &BTreeSet<SessionId>,
    ) -> impl Future<Output = Result<(), EndOccupantsError>> + Send;
}

/// Whoever ends a workspace from a terminal, which may be one in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// What their terminal is called.
    pub terminal: String,
    pub lobby: Lobby,
}

/// How the lobby is started when it does not run: where they go when their terminal ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lobby {
    /// What runs in it, as a line for the shell.
    pub command: String,
    pub directory: PathBuf,
}

/// What may end with a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MayEnd {
    /// Everything there, but for a session whose agent works and that was not `agreed` to end.
    UnlessItWorks { agreed: BTreeSet<SessionId> },
    /// Nothing: everything there ended before, so whoever is there now came since, and nobody was asked about them.
    NothingNew,
}

/// Something that komrade runs in a directory.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Occupant {
    pub id: SessionId,
    /// What it is called.
    pub name: String,
}

/// What the agent of an [`Occupant`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AgentIs {
    /// A turn of it runs, which is cut off when it ends.
    Working,
    /// It waits, or there is none.
    NotWorking,
    /// There was one, and nothing says whether it works, or runs at all.
    NotKnown,
}

/// What the forges say of the branches of workspaces.
pub trait Merges: Send + Sync {
    /// Whether a pull request of `branch` was merged with its head at exactly the commit that is checked out.
    ///
    /// Somebody waits for the end of a workspace, so this answers within seconds, or with why it does not know.
    fn merged_at(&self, branch: &BranchAt) -> impl Future<Output = MergedAt> + Send;
}

/// A branch that a worktree has checked out, at one commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchAt {
    pub repository: Repository,
    pub branch: BranchName,
    /// The hash git gives it.
    pub commit: String,
}

/// Whether what a worktree has checked out was merged, so that its commits are not lost with it, though no remote has
/// them: I squash-merge, and the branch is gone from the remote after that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergedAt {
    /// It was, with the pull request of this number.
    Merged { pull_request: u64 },
    /// Its forge says of no pull request of this branch, by this name and in this repository, that it was merged at that
    /// commit.
    NotMerged {
        repository: Repository,
        branch: BranchName,
    },
    /// It is not known: `reason` says why it could not be asked.
    NotAnswered { reason: String },
    /// Komrade knows no forge of its repository.
    NoForge,
}

impl fmt::Display for MergedAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Merged { pull_request } => write!(f, "its own commits were merged as #{pull_request}"),
            Self::NotMerged { repository, branch } => write!(f, "no pull request of the branch `{branch}` in `{repository}` was merged at the commit that is checked out"),
            Self::NotAnswered { reason } => {
                write!(f, "whether it was merged could not be asked: {reason}")
            }
            Self::NoForge => {
                f.write_str("whether it was merged is not known: its repository is on no forge that komrade asks")
            }
        }
    }
}

/// Why it was not kept that what runs in a directory is part of its workspace.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct EnrollError {
    pub reason: String,
}

/// Why something may still run in a workspace.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VacateError {
    /// Nothing ended: agents work in these, which nobody agreed to end.
    #[error(
        "agents work in sessions that nobody agreed to end: {}",
        names(working)
    )]
    HeldBack { working: BTreeSet<Occupant> },
    /// Nothing ended.
    #[error("{reason}")]
    NothingEnded { reason: String },
    /// Something ended, or may have: that is not known either when nobody answered in time.
    #[error(
        "{reason}. Asking again goes on with the end, and so does the next start of the daemon, unless work would be \
         lost or an agent works"
    )]
    NotAllEnded { reason: String },
}

impl VacateError {
    /// That `occupants` came after everything there had ended, so that they stay.
    pub fn came_since(occupants: &BTreeSet<Occupant>) -> Self {
        Self::NothingEnded {
            reason: format!(
                "{} came there after the end had begun, and nobody was asked about that",
                names(occupants)
            ),
        }
    }
}

fn names(occupants: &BTreeSet<Occupant>) -> String {
    let each: Vec<_> = occupants
        .iter()
        .map(|it| format!("`{}`", it.name))
        .collect();
    each.join(", ")
}

/// Why something may still run in a directory.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct EndOccupantsError {
    pub reason: String,
}

/// Why it is not known what runs in a directory.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what runs there is not known: {reason}")]
pub struct ReadOccupantsError {
    pub reason: String,
}

/// The names that a new workspace cannot have.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Taken {
    /// The branches of each clone, by its path: its own, and those of its `origin` as last fetched.
    pub branches: BTreeMap<PathBuf, BTreeSet<BranchName>>,
    /// Those of them that are checked out, by the same path, each with where: in a worktree of that clone, whatever
    /// directory it is in, or in the clone itself.
    pub checked_out: BTreeMap<PathBuf, BTreeMap<BranchName, PathBuf>>,
    /// Those of them that were to be compared, by the same path.
    pub standings: BTreeMap<PathBuf, BTreeMap<BranchName, Standing>>,
    /// The names of everything in the directory it goes in.
    pub entries: BTreeSet<String>,
}

/// How a branch of a clone and the one of its `origin`, as last fetched, stand to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The clone alone has it.
    NotOnOrigin,
    /// `origin` alone has it.
    OnOriginAlone,
    /// Neither the clone nor its `origin`, as last fetched, has it. Its forge says that it is there.
    NotFetched,
    /// `ahead` commits are on the one of the clone alone, and `behind` on the one of `origin` alone.
    Both { ahead: usize, behind: usize },
}

impl Standing {
    /// Whether what starts from the branch starts from the one of `origin`: the one of the clone may be old, and it
    /// counts only for commits of its own.
    pub fn starts_from_origin(self) -> bool {
        matches!(self, Self::OnOriginAlone | Self::Both { ahead: 0, .. })
    }
}

/// Why it is not known which names are taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{}` could not be read: {reason}", path.display())]
pub struct ReadTakenError {
    pub path: PathBuf,
    pub reason: String,
}

/// Why a clone was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MakeCloneError {
    #[error("there is something else at `{}` already", path.display())]
    PathTaken { path: PathBuf },
    #[error(
        "`{url}` takes none of the keys of this machine: add the public key of one to the account there that may read \
         it: {reason}"
    )]
    KeyRefused { url: String, reason: String },
    /// I have to look at its key once: nobody else can say that it is the right one.
    #[error(
        "this machine does not know the host of `{url}`: connect to that host with `ssh` on this machine once, and \
         accept its key: {reason}"
    )]
    HostUnknown { url: String, reason: String },
    #[error("`{url}` was not cloned: {reason}")]
    NotCloned { url: String, reason: String },
}

/// A worktree that is not there yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeToMake {
    /// The clone it shares: where that is, or any worktree of it.
    pub clone: PathBuf,
    pub path: PathBuf,
    /// What it has checked out.
    pub branch: BranchName,
    pub start: BranchStart,
    pub at_path: AtPath,
}

/// What is expected at the path of a worktree that is to be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtPath {
    Nothing,
    /// The same worktree, which was cut off while it was made or taken back, with no symbolic link between it and `within`, the
    /// directory of its project.
    HalfMade {
        within: PathBuf,
    },
}

/// Where the branch of a new worktree comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchStart {
    /// It is there already, in the clone, or on its `origin` alone as last fetched. That one is made in the clone, and
    /// follows the one on `origin`.
    Existing,
    /// It is new, from the default branch: as `origin` had it when last fetched, because the one in the clone is
    /// often behind.
    DefaultBranch,
    /// It is new, from `base`: as `origin` had it when last fetched, unless the one in the clone
    /// [has commits of its own](Standing::starts_from_origin), as one that it is stacked on may.
    Branch { base: BranchName },
}

/// A worktree as it was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadeWorktree {
    /// The hash git gives the commit that it has checked out.
    pub commit: String,
    pub branch: BranchOfMade,
}

/// Whose the branch of a worktree is that was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchOfMade {
    /// It was made with the worktree.
    New,
    /// It was in the clone before.
    WasThere,
}

/// What stays of a worktree that was to be taken back.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TakeBackError {
    #[error("{error}")]
    Worktree { error: RemoveWorktreeError },
    /// The worktree is gone.
    #[error("the branch `{branch}` was not removed: {reason}")]
    Branch { branch: BranchName, reason: String },
    /// Somebody opened a session while the others were made, or may have. Its directory would go.
    #[error("the worktree `{}` stays, because {error}", path.display())]
    InUse { path: PathBuf, error: Occupied },
}

impl TakeBackError {
    /// Whether a worktree is there still, whose place it says.
    fn names_a_worktree(&self) -> bool {
        match self {
            Self::Worktree { error } => match error {
                RemoveWorktreeError::WorkWouldBeLost { .. }
                | RemoveWorktreeError::HoldsRepository { .. }
                | RemoveWorktreeError::IsClone { .. }
                | RemoveWorktreeError::NotRemoved { .. }
                | RemoveWorktreeError::GitAtWork { .. }
                | RemoveWorktreeError::HalfRemoved { .. }
                | RemoveWorktreeError::WithoutGit { .. } => true,
                RemoveWorktreeError::NothingFound { .. } => false,
            },
            Self::InUse { .. } => true,
            Self::Branch { .. } => false,
        }
    }
}

/// Why nothing of a workspace is removed: komrade runs something in it, or may.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Occupied {
    #[error("these sessions are in its workspace: {}", names(sessions))]
    By { sessions: BTreeSet<Occupant> },
    #[error("there may be a session in its workspace: {error}")]
    Perhaps { error: ReadOccupantsError },
}

impl Occupied {
    /// While `there` runs in the workspace, when that is a reason.
    pub fn while_there(there: Result<BTreeSet<Occupant>, ReadOccupantsError>) -> Option<Self> {
        match there {
            Ok(sessions) if sessions.is_empty() => None,
            Ok(sessions) => Some(Self::By { sessions }),
            Err(error) => Some(Self::Perhaps { error }),
        }
    }
}

/// Why the worktrees of a workspace were not all made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{error}{}{}", and_left(left), and_directory(directory.as_deref()))]
pub struct WorktreesNotMade {
    /// Of the first that was not.
    pub error: MakeWorktreeError,
    /// What stays of those before it that were to be [taken back](IfOneFails::TakeBack).
    pub left: Vec<TakeBackError>,
    /// The directory of the workspace, when it was to go with them and was not removed.
    pub directory: Option<Box<LeftBehind>>,
}

impl WorktreesNotMade {
    /// Whether it says of a worktree that is there still where that is, and so which directory stays.
    pub(crate) fn names_a_worktree(&self) -> bool {
        let of_the_first = match &self.error {
            MakeWorktreeError::HalfMade { error, .. } => error.names_a_worktree(),
            MakeWorktreeError::GitAtWork { .. } => true,
            MakeWorktreeError::NoBranch { .. }
            | MakeWorktreeError::BranchTaken { .. }
            | MakeWorktreeError::PathTaken { .. }
            | MakeWorktreeError::NotMade { .. } => false,
        };
        of_the_first || self.left.iter().any(TakeBackError::names_a_worktree)
    }
}

fn and_left(left: &[TakeBackError]) -> String {
    left.iter().map(|error| format!("; {error}")).collect()
}

/// That `directory` of a workspace stays which was not made, as the end of a sentence that says why it was not.
pub(crate) fn and_directory(directory: Option<&LeftBehind>) -> String {
    directory
        .map(|directory| format!(". The directory {directory}"))
        .unwrap_or_default()
}

/// What becomes of the worktrees that were made before the one that was not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IfOneFails {
    /// They are taken back, and then `directory_above` goes, which held them, when nothing is left in it. Neither goes
    /// while a session is there, or may be ([`Occupied::while_there`]).
    TakeBack {
        /// The directory of their project.
        within: PathBuf,
        directory_above: Option<PathBuf>,
    },
    /// They stay.
    Keep,
}

/// Why a worktree was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MakeWorktreeError {
    #[error("there is no branch `{branch}`")]
    NoBranch { branch: BranchName },
    #[error("there is a branch `{branch}` already")]
    BranchTaken { branch: BranchName },
    #[error("there is something at `{}` already", path.display())]
    PathTaken { path: PathBuf },
    #[error("the worktree `{}` was not made: {reason}", path.display())]
    NotMade { path: PathBuf, reason: String },
    /// A git that an earlier daemon started still works in its clone, and may be making it. That ends by itself.
    #[error("the worktree `{}` is not made yet: git is still at work in its clone", path.display())]
    GitAtWork { path: PathBuf },
    /// Something of it is there all the same: `error` says what.
    #[error("the worktree `{}` was not made whole: {reason}: {error}", path.display())]
    HalfMade {
        path: PathBuf,
        reason: String,
        error: Box<TakeBackError>,
    },
}

/// The work in a worktree that is nowhere else, its submodules among it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkToLose {
    /// The files that are changed or new, and not committed. One that git ignores does not count.
    pub uncommitted: usize,
    /// The commits of what is checked out that are on no remote. In a submodule, those of every branch, stash and tag.
    pub unpushed: usize,
    /// The commits that only a tag holds, in a clone that would go too: its remote may have the tag, and git does not
    /// know.
    pub only_tagged: usize,
}

impl fmt::Display for WorkToLose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} files not committed, {} commits on no remote",
            self.uncommitted, self.unpushed
        )?;
        match self.only_tagged {
            0 => Ok(()),
            only_tagged => write!(
                f,
                ", {only_tagged} commits that only a tag holds, which may be on no remote"
            ),
        }
    }
}

impl WorkToLose {
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    /// What is left of it when the commits up to `head`, which are among it, are somewhere else after all.
    #[must_use]
    pub fn without_commits_of(self, head: &HeadAt) -> Self {
        Self {
            unpushed: self.unpushed.saturating_sub(head.unpushed),
            ..self
        }
    }
}

/// The commit that a worktree has checked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadAt {
    /// The hash git gives it.
    pub commit: String,
    /// How many commits up to this one are on no remote. [`WorkToLose::unpushed`] counts them too.
    pub unpushed: usize,
}

/// The work in the worktree at `path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkAt {
    pub path: PathBuf,
    /// Whether a worktree is there. When none is, that is certain.
    pub is_there: bool,
    /// The repository that the `origin` of its clone names now. None when that names none, or nothing is there.
    pub repository: Option<Repository>,
    /// What it has checked out now, or the branch that is rebased in it. None when HEAD is detached for anything else, or
    /// nothing is there.
    pub branch: Option<BranchName>,
    /// None when nothing is there, or no commit yet.
    pub head: Option<HeadAt>,
    pub work: WorkToLose,
    /// Every other git repository or worktree in it, by its path, and each folder in it that is a workspace's.
    pub nested: Vec<Nested>,
    /// The linked worktrees somewhere else of every repository that would go: of the clone itself, of each that is
    /// nested in it, and of each submodule. Their files stay, and git cannot read them any more.
    pub worktrees: BTreeSet<PathBuf>,
}

/// Another git repository or worktree in a worktree, at any depth, whether git ignores it or not. It would go with the
/// worktree. A submodule is none: its work is the worktree's.
///
/// A directory that cannot be searched counts as one, because there may be one in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nested {
    pub path: PathBuf,
    /// The work in it that is nowhere else, of all its branches when it is a clone itself, or why that is not known.
    pub work: Result<WorkToLose, NestedNotKnown>,
}

/// Why it is not known what would be lost with something [`Nested`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NestedNotKnown {
    #[error("{reason}")]
    NotRead { reason: String },
    /// It is a place that `workspace` names, with files and without a `.git`: a worktree that lost it, or the directory
    /// above its worktrees. Git says nothing of them.
    #[error(
        "it is a folder of the workspace `{workspace}` and no git repository, so nobody knows what is in its files"
    )]
    IsFolder { workspace: WorkspaceAddress },
}

impl Nested {
    /// Whether it is only a folder of a workspace, with files.
    pub fn is_folder(&self) -> bool {
        match &self.work {
            Err(NestedNotKnown::IsFolder { .. }) => true,
            Ok(_) | Err(NestedNotKnown::NotRead { .. }) => false,
        }
    }
}

/// Why it is not known what a worktree holds.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadWorktreeError {
    #[error("the worktree `{}` could not be read: {reason}", path.display())]
    NotRead {
        path: PathBuf,
        reason: String,
        /// What was found in it all the same.
        nested: Vec<Nested>,
        /// As [`WorkAt::worktrees`].
        worktrees: BTreeSet<PathBuf>,
    },
    /// Whatever it holds, [`remove`](Checkouts::remove) refuses it, also when its work may be lost. So it is when the
    /// worktrees of a repository that would go cannot be listed: nobody can agree to what is not named.
    #[error("the worktree `{}` cannot be removed: {reason}", path.display())]
    Stays { path: PathBuf, reason: String },
    /// Nothing is there, and it may be somewhere that cannot be read now: `reason` says why.
    #[error("nothing is at `{}`, and {reason}", path.display())]
    NothingFound { path: PathBuf, reason: String },
    /// Files are there, and its `.git` is gone, so nobody can say what is in them.
    #[error("the `.git` of `{}` is gone, and files are left there", path.display())]
    WithoutGit { path: PathBuf },
}

/// What is left on the disk after something was removed: of a clone that could not be deleted, or the directory of a
/// workspace, which holds something else than its worktrees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftBehind {
    /// The hidden directory that the rest of the clone is in, or the directory of the workspace.
    pub path: PathBuf,
    pub reason: String,
}

impl fmt::Display for LeftBehind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { path, reason } = self;
        write!(f, "`{}` was not removed, because {reason}", path.display())
    }
}

/// What cleaning the build directories of a worktree did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cleaned {
    /// How much those took that went.
    pub bytes: u64,
    /// Those that stay, because another repository or worktree is in them, or may be: they could not be searched whole.
    pub kept: BTreeSet<PathBuf>,
}

/// Why the build directories of a worktree were not measured or cleaned.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the build directories of `{}` could not be read or removed: {reason}", path.display())]
pub struct BuildDirectoriesError {
    pub path: PathBuf,
    pub reason: String,
}

impl RemoveWorktreeError {
    /// Why a worktree stays for [`GitAtWork`](Self::GitAtWork), for whoever names its place themselves.
    pub(crate) const GIT_AT_WORK: &str = "git is still at work in its clone";

    /// Where the worktree or the clone is that it is about.
    pub fn path(&self) -> &Path {
        match self {
            Self::WorkWouldBeLost { path, .. }
            | Self::HoldsRepository { path, .. }
            | Self::IsClone { path }
            | Self::NotRemoved { path, .. }
            | Self::GitAtWork { path }
            | Self::HalfRemoved { path, .. }
            | Self::NothingFound { path, .. }
            | Self::WithoutGit { path } => path,
        }
    }

    /// Whether no worktree is known there any more, so that there is only something to forget.
    pub fn is_only_forgotten(&self) -> bool {
        match self {
            Self::WorkWouldBeLost { .. }
            | Self::HoldsRepository { .. }
            | Self::IsClone { .. }
            | Self::NotRemoved { .. }
            | Self::GitAtWork { .. }
            | Self::HalfRemoved { .. } => false,
            Self::NothingFound { .. } | Self::WithoutGit { .. } => true,
        }
    }
}

/// What to do with a worktree that holds work that is nowhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IfWorkIsLost {
    /// Leave it as it is.
    Refuse,
    /// Remove it, and the work with it.
    LoseIt,
}

/// Why a worktree was not removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoveWorktreeError {
    #[error(
        "work in `{}` would be lost: {work}",
        path.display()
    )]
    WorkWouldBeLost { path: PathBuf, work: WorkToLose },
    /// Nobody agreed to lose it: I was not told of it, or did not name it.
    #[error(
        "the worktree `{}` holds another git repository, which would go with it, and nobody agreed to that: `{}`",
        path.display(),
        repository.display()
    )]
    HoldsRepository { path: PathBuf, repository: PathBuf },
    /// Every branch of the clone would go with it.
    #[error("`{}` is a clone, and no worktree of one", path.display())]
    IsClone { path: PathBuf },
    /// Every file of it is there.
    #[error("`{}` was not removed: {reason}", path.display())]
    NotRemoved { path: PathBuf, reason: String },
    /// A git that an earlier daemon started still works in its clone, and may be making it. That ends by itself.
    #[error("`{}` is not removed yet: {}", path.display(), Self::GIT_AT_WORK)]
    GitAtWork { path: PathBuf },
    /// Its removal began, and can go on.
    #[error("`{}` was not removed whole, and some of its files may be gone: {reason}", path.display())]
    HalfRemoved { path: PathBuf, reason: String },
    /// Nothing is there, and it may be somewhere that cannot be read now: `reason` says why.
    #[error("nothing is at `{}`, and {reason}", path.display())]
    NothingFound { path: PathBuf, reason: String },
    /// Files are there, and its `.git` is gone, so nobody can say whose they are. Each of them stays, also when its work
    /// may be lost.
    #[error("the `.git` of `{}` is gone, and the files that are left there stay", path.display())]
    WithoutGit { path: PathBuf },
}
