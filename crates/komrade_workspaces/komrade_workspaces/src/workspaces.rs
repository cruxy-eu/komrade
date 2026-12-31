//! The workspaces of a hub as a state machine: what a request does to them, and what follows from it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_kernel::{
    AskedBy, BranchName, ItemNumber, MachineName, NamedRepository, ProjectName, RemoteUrl,
    Repository, RepositoryCode, SessionId, WorkspaceAddress, WorkspaceName,
};

use crate::contracts::{
    AgentIs, BranchAt, Caller, EndOccupantsError, EnrollError, FetchBranchError, FindOutsideError,
    ForgottenClone, IfOneFails, IfWorkIsLost, KeptWorkspaces, LeftBehind, MakeCloneError,
    MakeWorktreeError, MayEnd, MergedAt, Nested, NestedNotKnown, Occupant, Premises,
    ReadOccupantsError, ReadTakenError, ReadWorktreeError, RemoveWorktreeError, Taken, VacateError,
    WorkAt, WorkToLose, WorkspaceStoreError, WorktreeToMake, WorktreesNotMade,
};
use crate::discovered::{self, Discovered, FoundCheckouts, OutsideWorktree, WorktreeKind};
use crate::item::{AskForge, FoundTitles, LookedUp, TitleWords};
use crate::naming::BranchNaming;
use crate::tree::Tree;
use crate::workspace::{ToAdopt, Unfinished, Workspace, WorkspaceDir, WorkspaceRepository};

mod adding;
mod claimed;
mod finishing;
mod leaving;
mod looking;
mod looking_up;
mod proposing;
mod removing;
mod renaming;
mod searching;
mod starting;
mod stating;
mod titles;

pub use adding::{AddRepository, AddRepositoryError};
use adding::{Joining, not_made};
pub use claimed::{Claimed, HeldBack};
use finishing::Resuming;
pub use leaving::LeftInError;
pub use looking::NoSuchWorkspace;
use looking_up::{Question, Remembered};
use proposing::Proposing;
pub use proposing::{
    BranchIn, BranchesToStartFrom, ListBranches, Proposal, Proposals, ProposeWorkspace,
    RepositoryBranches,
};
use removing::Removing;
pub use removing::{CloneToRemove, FilesLeft, RemoveCheckoutError, Removed, WhatToRemove};
pub use renaming::RenameWorkspaceError;
use searching::{FoundAll, LookedFor, Outside, Search, Searched};
use starting::{Held, Making, Starting};
pub use starting::{StartOn, StartWorkspace, StartWorkspaceError};
use titles::{TitleSearch, TitlesSaid};

/// The workspaces of the projects that this daemon is the hub of, and the worktrees that its machine found.
///
/// It hears of every project ([`Input::ProjectsStated`]), asks for what was kept of each ([`Output::Load`]), and
/// hands out no name in it before it knows that. What could not be read it asks for again with the next search.
///
/// It has the directory of a project searched ([`Output::Search`]) once it is stated, each time that is due
/// ([`Input::SearchDue`]) or asked for ([`Input::SearchNow`]), and when a worktree is to be adopted that no search found: that request waits for it.
///
/// It carries out one request at a time, and the others wait: a workspace is there once it was kept
/// ([`Output::Save`], [`Input::Saved`]), and when it could not be, the request is refused and nothing changed.
///
/// A workspace on a repository that this machine has no clone of is held until the clone is there ([`Output::Clone`],
/// [`Input::Cloned`]), and is then asked for again. That can take minutes, so the other requests do not wait for it.
///
/// Starting one first asks which names are taken, then keeps the workspace, and only then has its worktrees made.
/// When one is not, what was made is taken back and the record is withdrawn ([`Output::Withdraw`]): the workspace
/// stays only when something of it could not be taken back, as while a session is in it, or when the withdrawal could
/// not be kept. One whose making
/// was cut off, and that is [finished](Request::Finish) later, keeps what was made. That all were made is kept too.
///
/// A repository that joins a workspace goes the same way ([`Request::AddRepository`]), and the worktrees that are there
/// are not touched: when the new one is not made, the workspace is kept as it was.
///
/// Archiving and removing first look at the work in every worktree. Where commits are on no remote, they ask whether
/// the branch was merged at the commit that is checked out ([`Output::AskMerged`]), which makes them no work to lose.
/// Last they ask what runs there ([`Output::ReadOccupantsOf`]): an agent that works holds them back until the request
/// names its session. Then they keep that it was asked, then have everything
/// end that komrade runs there ([`Output::Vacate`]), and only then remove the worktrees. So what is refused before it
/// was kept has ended nothing. When something still runs there, no worktree goes. When a worktree stays, the
/// workspace stays too, and asking again goes on from there.
///
/// A daemon may end in the middle of either. The one that starts next finishes what was kept as [`Unfinished`]
/// ([`Workspaces::unfinished`], [`Request::Finish`]), and touches the worktrees of no other workspace: one that is
/// missing there was removed by hand.
///
/// A worktree or a clone that is no workspace is removed in the same way ([`Request::Remove`]), but for what runs there:
/// that is asked for last ([`Output::ReadOccupants`]). It ends only when each is one that the request names
/// ([`Output::EndOccupants`]), and holds the removal back otherwise. So a refusal has ended nothing.
///
/// It says everything it knows as one [`Tree`] each time that is another one ([`WorkspacesEvent::TreeStated`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspaces {
    this_machine: MachineName,
    naming: BranchNaming,
    projects: BTreeMap<ProjectName, Project>,
    /// The hub of each project that has another one than this daemon.
    elsewhere: BTreeMap<ProjectName, MachineName>,
    /// What the last search of each directory found.
    found: FoundCheckouts,
    outside: Outside,
    /// The searches that run, by their directories.
    searches: BTreeMap<PathBuf, Search>,
    /// The directories that are searched for somebody who began to look, until that ended.
    renewed: BTreeSet<PathBuf>,
    /// What waits for one of them to find it.
    looked_for: Vec<LookedFor>,
    /// Those of them that a search came back for, until they are carried out.
    was_looked_for: BTreeSet<RequestId>,
    pending: Option<Pending>,
    waiting: VecDeque<(RequestId, Request)>,
    /// What only waits until it is known which names are taken.
    proposing: BTreeMap<RequestId, Proposing>,
    /// What waits until the forges said what has a number.
    looking_up: BTreeMap<RequestId, (ProposeWorkspace, Question)>,
    /// What the forges said last of a number that I typed. It is asked for again after a while.
    remembered: Option<Remembered>,
    /// Those who wait to hear which titles have the words that they typed.
    finding_titles: BTreeMap<RequestId, (ProposeWorkspace, TitleSearch)>,
    /// What the forges said last of the words of a title.
    titles_said: Option<TitlesSaid>,
    /// The workspaces that wait for the branch that they check out to be fetched.
    fetching: BTreeMap<RequestId, StartWorkspace>,
    /// Those of them whose branch was fetched, until they are carried out.
    was_fetched: BTreeSet<RequestId>,
    /// The clones that are being made, by their paths.
    cloning: BTreeMap<PathBuf, RemoteUrl>,
    /// The workspaces that wait for some of those.
    held: Vec<Held>,
    /// How the last try went of those that this daemon began to make or to end, or was asked to finish. What is
    /// unfinished and not among them was cut off before it started. They stay when their project goes, which may come
    /// back.
    last_tries: BTreeMap<WorkspaceAddress, LastTry>,
    /// Who asked for each request that is not answered yet.
    asked_by: BTreeMap<RequestId, AskedBy>,
    /// The workspaces that are to be finished or to end, by the requests that are not answered yet.
    asked_about: BTreeMap<RequestId, WorkspaceAddress>,
    /// Why the last try did not finish a workspace, of those that are unfinished.
    not_finished: BTreeMap<WorkspaceAddress, String>,
    /// How each workspace is to be kept whose end failed, where that could not be kept: the disk still says that it
    /// goes, or that its work may be lost.
    to_put_right: BTreeMap<WorkspaceAddress, Workspace>,
    /// The projects whose records of clones are being dropped. One that is declared again meanwhile is read after that.
    dropping: BTreeSet<ProjectName>,
    /// The tree that was said last, and its moment.
    stated: Option<(Tree, DateTime<Utc>)>,
}

/// How far the last try came to make or to end a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LastTry {
    /// It goes on, or is through. When it failed, it waits for me, or for the next daemon.
    Begun,
    /// A git of an earlier daemon was still at work. It counts as cut off again when the next search is due.
    MetGit,
    /// The workspaces of a project in or around it were still being read. It counts as cut off again, as it was tried
    /// `again` then, once none is read any more. That is short: what may be lost is what was there when I agreed.
    MetNotLoaded { again: Tried },
    /// That search is due.
    IsDue,
    /// It is asked for again because of that. When this fails for another reason, it waits as one that was begun.
    GoesOn,
}

/// The request that is being carried out, and what it waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    id: RequestId,
    step: Step,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// The adopted workspace is being kept.
    Adopting(Workspace),
    /// What runs in the adopted workspace is becoming part of it.
    Enrolling(Workspace),
    /// Which names are taken is being read, and nothing changed yet.
    Naming(Starting),
    /// The new workspace is being kept.
    Placing(Making),
    /// Which names are taken is being read, for the worktrees that a start which was cut off did not make.
    Resuming(Resuming),
    /// Its worktrees are being made.
    Making(Making),
    /// Which names are taken is being read, for a repository that joins a workspace, and nothing changed yet.
    Joining(Box<Joining>),
    /// The workspace is being kept with that repository.
    Extending(Making),
    /// The workspace is being kept without that repository again, because its worktree was not made: nothing of that is
    /// left.
    LeavingOut {
        workspace: Workspace,
        repository: Repository,
        error: MakeWorktreeError,
    },
    /// Its record is being withdrawn, because its worktrees were not made: nothing of them is left.
    TakingBack {
        workspace: Workspace,
        error: MakeWorktreeError,
        directory: Option<Box<LeftBehind>>,
    },
    /// That they were all made is being kept.
    Settling {
        workspace: Workspace,
        /// The workspace as it was kept last, with what is finished now.
        before: Workspace,
    },
    /// The worktrees are looked at, and nothing changed yet.
    Reading(Ending),
    /// Where the worktrees that would lose their clone really are, and where the workspaces are, is read.
    Resolving(Ending, Looked),
    /// Whether the branches with commits that are on no remote were merged is asked, and nothing changed yet.
    Asking(Ending, Looked),
    /// What is part of it is read, with what is known of its merges, and nothing changed yet.
    Counting(Ending, Looked, BTreeMap<PathBuf, MergedAt>),
    /// That it goes is being kept.
    Marking(Marked),
    /// What komrade runs in it is ending.
    Vacating(Marked),
    /// Its worktrees are being removed.
    Clearing(Ending),
    /// That they were all removed is being kept, of a workspace that is archived.
    Archiving(Ending),
    /// What the disk says of it is being put right, because its end failed with `error`: that its work may be lost no
    /// more, or that it does not go at all.
    PuttingRight {
        right: Workspace,
        /// As it is held when that is not kept.
        otherwise: Workspace,
        error: Box<EndWorkspaceError>,
    },
    /// Its record is being removed.
    Forgetting(Ending),
    /// The workspace is being kept with another title.
    Renaming(Workspace),
    /// The record of a workspace that cannot be read is being removed.
    Dropping(WorkspaceAddress),
    /// A worktree or a clone that is no workspace is looked at, and nothing changed yet.
    ReadingCheckout(Removing),
    /// Where everything that would go with it really is, and where the workspaces are, is read.
    ResolvingCheckout(Removing, Looked),
    /// Whether its branch was merged is asked.
    AskingCheckout(Removing, Looked),
    /// What runs in it is read.
    CheckingCheckout(Removing),
    /// What runs in it is being ended.
    ClearingCheckout(Removing),
    /// What still runs in it is read, because something did not end: `reason` says why.
    RecountingCheckout { removing: Removing, reason: String },
    /// It is being removed.
    RemovingCheckout(Removing),
}

/// A workspace that is archived or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ending {
    workspace: Workspace,
    how: End,
    worktrees: Vec<PathBuf>,
    /// Where it is, but for its worktrees.
    directory: Option<PathBuf>,
    of_others: Vec<PathBuf>,
    /// The directory of its project.
    within: PathBuf,
    directory_above: Option<PathBuf>,
    consent: Consent,
    caller: Option<Caller>,
    tried: Tried,
    /// The projects whose workspaces were not known when it was looked at what is in the worktrees.
    not_loaded: Vec<NotLoaded>,
    /// The projects that were declared then.
    declared: Declared,
    /// Where nothing was found of it, though it may be somewhere that cannot be read.
    nothing_at: BTreeSet<PathBuf>,
    /// Its worktrees that lost their `.git`, and whose files stay.
    files_at: BTreeSet<PathBuf>,
    /// The worktrees that lose their clone with it, as was agreed to, and those of them that are its own.
    losing_clone: BTreeSet<PathBuf>,
    /// Its worktrees whose commits are on no remote, and were merged.
    merged: BTreeMap<PathBuf, Merge>,
    /// The directory that held its worktrees, when it stays.
    left: Option<LeftBehind>,
}

/// The projects with a directory on this machine, each with that.
type Declared = BTreeMap<ProjectName, PathBuf>;

/// A project whose workspaces are not known.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NotLoaded {
    project: ProjectName,
    directory: PathBuf,
    why: NotReady,
}

/// A workspace of which it is kept that it goes, or is about to be, and of which nothing ended yet.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Marked {
    ending: Ending,
    /// As it was kept before that.
    before: Workspace,
    /// Everything that was agreed to.
    gives_up: ToGiveUp,
}

/// A merge of what a worktree had checked out when it was looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Merge {
    commit: String,
    pull_request: u64,
}

/// What was seen in the worktrees of a workspace that is to end.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Looked {
    known: Vec<WorkAt>,
    nested: Vec<Nested>,
    /// Those elsewhere that would lose their clone.
    worktrees: BTreeSet<PathBuf>,
    not_read: Vec<Unknown>,
    not_found: Vec<Unknown>,
    without_git: BTreeSet<PathBuf>,
}

/// Whether somebody waits for the end of a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tried {
    /// It was asked for just now.
    AsAsked,
    /// It was cut off, and is tried again by itself.
    Again,
    /// The same by a search, after a git was in the way. Everything that ran there had ended by then.
    AfterGit,
}

/// What may be given up for a workspace to end, by the places of its worktrees and by its sessions. It counts for one
/// try, and for no other worktree or session: what [is not agreed to](EndWorkspaceError::ConsentNeeded) stops the end before anything goes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Consent {
    /// Nothing was found there, or files without their `.git`, and the worktree is forgotten. One that turns out to be
    /// there after all stays, and so do the files.
    pub forget: BTreeSet<PathBuf>,
    /// The work there goes with its worktree, also when it could not be read what that is, and also what came since I
    /// was told. A repository that is [nested](Nested) in a worktree goes only when its own path is here too,
    /// and so does the clone of a worktree elsewhere.
    pub lose_work: BTreeSet<PathBuf>,
    /// The sessions that may end while their agents work. Any other ends too, once no agent that works is left out here.
    pub end_sessions: BTreeSet<SessionId>,
}

/// The place of a worktree of which something is not known: `reason` says why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unknown {
    pub path: PathBuf,
    pub reason: String,
}

/// A worktree that goes with its workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeToRemove {
    pub path: PathBuf,
    pub if_work_is_lost: IfWorkIsLost,
    /// The other repositories in it that may go with it, and the worktrees elsewhere that may lose their clone.
    pub named: BTreeSet<PathBuf>,
    /// The commit that its branch was merged at. While that one is checked out, its commits are not lost, and nothing
    /// else is covered.
    pub merged_at: Option<String>,
}

/// How a workspace ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Its worktrees go. Its branches stay in the clone, and its record at its hub.
    Archive,
    /// Its worktrees and its record go. Its branches stay in the clone, and its name stays taken.
    Remove,
}

/// What is known of one project.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Project {
    /// As it was stated last.
    stated: HubProject,
    searched: Searched,
    /// Of its directory. It goes with `searched`: [`Project::take_searched`] sets both.
    found_all: FoundAll,
    /// Whether komrade removed worktrees in its directory since a search found something there: when nothing else is
    /// known there, it is empty because of that.
    is_cleared: bool,
    kept: Kept,
    /// Whether what was kept of it could not be read, and is being read once more.
    is_read_again: bool,
}

/// Why what is in a project is not known.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectUnavailable {
    /// What was kept of it could not be read.
    #[error("{error}")]
    NotKept { error: WorkspaceStoreError },
    /// Its directory, or one around it, could not be searched: its disk may be gone. The next search may.
    #[error("`{}` cannot be read: {reason}", path.display())]
    NotSearched { path: PathBuf, reason: String },
    /// Nothing at all is in its directory, and it has, or had, workspaces or worktrees on this machine.
    #[error(
        "`{}` is empty, and the project has, or had, workspaces or worktrees on this machine: its disk may be missing. \
         If it is not, put a clone there and ask again",
        path.display()
    )]
    Emptied { path: PathBuf },
}

/// Why nothing can be done in a project now.
#[derive(Debug, Clone, PartialEq, Eq)]
enum NotReady {
    /// Its workspaces are being read, or its directory was not searched yet.
    Reading,
    Unavailable {
        error: ProjectUnavailable,
    },
}

/// What was kept of the workspaces of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kept {
    /// It was asked for, and is on its way.
    Loading,
    /// It could not be read, so no name is handed out.
    Unavailable { error: WorkspaceStoreError },
    Loaded {
        workspaces: BTreeMap<WorkspaceAddress, Workspace>,
        /// Every name that is taken by no workspace among those: of those that were removed, and of the unreadable.
        retired: BTreeSet<WorkspaceAddress>,
        /// Those among them that one clone may be again.
        forgotten: BTreeMap<WorkspaceAddress, ForgottenClone>,
        unreadable: BTreeMap<WorkspaceAddress, Unreadable>,
    },
}

/// A workspace whose record cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Unreadable {
    /// Where it is, or where it would have been started when its record does not say it.
    directory: WorkspaceDir,
    reason: String,
}

/// A project whose hub this daemon is, with its directory on this machine, when it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubProject {
    pub name: ProjectName,
    /// Its other names, which find it in a request.
    pub aliases: BTreeSet<ProjectName>,
    pub directory: Option<PathBuf>,
    /// The repositories that were named for it. Those of the clones found below its directory are its own too.
    pub repositories: BTreeSet<NamedRepository>,
    /// Those that a new workspace takes when none is named, which are its own too. All of them when there are none
    /// here.
    pub default_repositories: BTreeSet<NamedRepository>,
    /// The short names of repositories, its own among them, which a number may have in front: `kp#12`.
    pub codes: BTreeMap<Repository, RepositoryCode>,
}

/// What names a request, so the edge knows which answer is whose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(u64);

impl RequestId {
    pub const fn new(number: u64) -> Self {
        Self(number)
    }

    pub const fn number(self) -> u64 {
        self.0
    }
}

/// What a client asks of the workspaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Make the discovered worktree at `path` a workspace of the project it is below, called `name`, or by the name
    /// that komrade proposes from its directory.
    Adopt {
        path: PathBuf,
        name: Option<WorkspaceName>,
    },
    /// Start a workspace.
    Start(StartWorkspace),
    /// Say what a workspace that I ask for would be, and change nothing. It waits for no other request.
    Propose(ProposeWorkspace),
    /// List the branches that one can start from. It waits for no other request.
    ListBranches(ListBranches),
    /// Add a repository to a workspace.
    AddRepository(AddRepository),
    /// Call `workspace` by another title. Its name stays.
    Rename {
        workspace: WorkspaceAddress,
        title: String,
    },
    /// Archive or remove `workspace`. One that was asked for before, and did not end, goes on.
    End {
        workspace: WorkspaceAddress,
        how: End,
        consent: Consent,
        /// Who asks, when they are in a terminal: it may end with the workspace.
        caller: Option<Caller>,
    },
    /// Finish `workspace`, one of the [unfinished](Workspaces::unfinished): make the worktrees that are missing, or
    /// remove those that are left. It is answered as what was begun: [`Answer::Started`],
    /// [`Answer::RepositoryAdded`] or [`Answer::Ended`].
    Finish { workspace: WorkspaceAddress },
    /// Drop the record of `workspace`, which cannot be read. Nothing else of it is touched, and its name stays taken.
    Forget { workspace: WorkspaceAddress },
    /// Remove the worktree or the clone at `path`, which is no workspace.
    Remove {
        path: PathBuf,
        what: WhatToRemove,
        /// What may be lost, as [`Consent::lose_work`] says it: this one, each repository nested in it, and each
        /// worktree elsewhere of a clone.
        lose_work: BTreeSet<PathBuf>,
        /// What may end that runs there.
        end: BTreeSet<SessionId>,
    },
}

/// What a [`Request`] is answered with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Adopted(Result<Workspace, AdoptError>),
    /// The workspace, with its worktrees made.
    Started(Result<Workspace, StartWorkspaceError>),
    Proposed(Result<Proposals, StartWorkspaceError>),
    Branches(Result<BranchesToStartFrom, StartWorkspaceError>),
    /// The workspace, with the worktree of its new repository made.
    RepositoryAdded(Result<Workspace, AddRepositoryError>),
    Renamed(Result<Workspace, RenameWorkspaceError>),
    /// The workspace as it was last.
    Ended(Result<Workspace, EndWorkspaceError>),
    /// The workspace as it was last, which ended, with what I may want to know of its worktrees and its directory.
    EndedNoting {
        workspace: Workspace,
        /// Where nothing was found, though it may be somewhere that cannot be read.
        nothing_at: BTreeSet<PathBuf>,
        /// Where its files stay, because their `.git` is gone.
        files_at: BTreeSet<PathBuf>,
        /// Those whose commits were on no remote, each with the pull request that they were merged with.
        merged: BTreeMap<PathBuf, u64>,
        /// The directory that held them, when it stays because something else is in it.
        left: Option<LeftBehind>,
    },
    /// Nothing of the workspace was cut off, or it is not there any more.
    NothingToFinish {
        workspace: WorkspaceAddress,
    },
    /// The workspace whose record was dropped.
    Forgotten(Result<WorkspaceAddress, ForgetWorkspaceError>),
    Removed(Result<Removed, RemoveCheckoutError>),
}

/// Why the record of a workspace was not dropped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgetWorkspaceError {
    #[error("there is no workspace `{workspace}`")]
    NoWorkspace { workspace: WorkspaceAddress },
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {error}")]
    Unavailable {
        project: ProjectName,
        error: WorkspaceStoreError,
    },
    /// It is archived or removed as any other.
    #[error("the record of the workspace `{workspace}` can be read")]
    Readable { workspace: WorkspaceAddress },
    #[error("the record of the workspace `{workspace}` was not removed: {error}")]
    NotForgotten {
        workspace: WorkspaceAddress,
        error: WorkspaceStoreError,
    },
}

/// Why a workspace was not archived or removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EndWorkspaceError {
    #[error("there is no workspace `{workspace}`")]
    NoWorkspace { workspace: WorkspaceAddress },
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {error}")]
    Unavailable {
        project: ProjectName,
        error: ProjectUnavailable,
    },
    /// It can only be [forgotten](Request::Forget): where its worktrees are is not known for sure.
    #[error("the record of the workspace `{workspace}` cannot be read: {reason}")]
    Unreadable {
        workspace: WorkspaceAddress,
        reason: String,
    },
    #[error("the workspace `{workspace}` is on the machine `{machine}`")]
    OnOtherMachine {
        workspace: WorkspaceAddress,
        machine: MachineName,
    },
    #[error("the project `{project}` has no directory on this machine")]
    NoDirectory { project: ProjectName },
    /// Every branch of the clone would go with it.
    #[error("the workspace `{workspace}` is the clone `{}` itself", path.display())]
    IsClone {
        workspace: WorkspaceAddress,
        path: PathBuf,
    },
    /// It ends with the [`Consent`] to lose what is at each path of `work`, `nested`, `worktrees` and `not_read`, to
    /// forget each of `not_found` and `without_git`, and to end each of `working`: all of them, also those that were agreed to. Nothing went, and nothing that runs there ended, unless
    /// a worktree was there when all were looked at, and was not found any more when it was to go.
    #[error("the workspace `{workspace}` did not end: {to_give_up}")]
    ConsentNeeded {
        workspace: WorkspaceAddress,
        to_give_up: Box<ToGiveUp>,
        /// How it goes when an end of it was begun and is not finished: the daemon goes on with that by itself, at the
        /// latest at its next start, whatever I answer now, unless work would be lost or an agent works.
        unfinished: Option<End>,
    },
    /// Nothing changed. No consent covers another workspace: that one is ended first.
    #[error(
        "the workspace `{nested}`, at `{}`, would go with the workspace `{workspace}`, or lose its clone: end that \
         one first",
        path.display()
    )]
    HoldsWorkspace {
        workspace: WorkspaceAddress,
        nested: Box<WorkspaceAddress>,
        path: PathBuf,
    },
    /// Nothing changed. It was to be forgotten, because nothing was found there before.
    #[error(
        "the worktree `{}` of the workspace `{workspace}` is there again, so it was not forgotten: end the workspace \
         as any other",
        path.display()
    )]
    FoundAgain {
        workspace: WorkspaceAddress,
        path: PathBuf,
    },
    /// Nothing changed.
    #[error("whether an agent works in the workspace `{workspace}` is not known: {error}")]
    OccupantsNotRead {
        workspace: WorkspaceAddress,
        error: ReadOccupantsError,
    },
    #[error("the end of the workspace `{workspace}` was not kept: {error}")]
    NotKept {
        workspace: WorkspaceAddress,
        error: WorkspaceStoreError,
    },
    /// No worktree went. When nothing ended, it is as it was. Otherwise it is kept that it goes, and asking again goes
    /// on.
    #[error("{}", still_runs(workspace, error))]
    Occupied {
        workspace: WorkspaceAddress,
        error: VacateError,
    },
    /// It did not end because of `error`, and the disk still says that it goes, or that its work may be lost.
    #[error(
        "{}. The next start of the daemon may go on with the end of the workspace `{workspace}`, and lose the work \
         that was agreed to, because that could not be taken back: {reason}",
        without_what_comes_next(error)
    )]
    NotTakenBack {
        workspace: WorkspaceAddress,
        error: Box<EndWorkspaceError>,
        reason: String,
    },
    /// It is kept that it goes, and asking again goes on. What komrade ran there may have ended.
    #[error("a worktree of the workspace `{workspace}` is still there: {error}")]
    WorktreeLeft {
        workspace: WorkspaceAddress,
        error: Box<RemoveWorktreeError>,
        /// Every worktree that did not go, once they were to: that one, and those after it.
        left: Vec<PathBuf>,
    },
}

fn still_runs(workspace: &WorkspaceAddress, why: &impl fmt::Display) -> String {
    format!("not everything that komrade runs in the workspace `{workspace}` ended: {why}")
}

/// What `error` says, but for the promise of [`VacateError::NotAllEnded`] that no work is lost at the next start.
fn without_what_comes_next(error: &EndWorkspaceError) -> String {
    match error {
        EndWorkspaceError::Occupied {
            workspace,
            error: VacateError::NotAllEnded { reason },
        } => still_runs(workspace, reason),
        other => other.to_string(),
    }
}

/// What a workspace has to give up to end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToGiveUp {
    /// Each worktree with work that is nowhere else.
    pub work: Vec<WorkAt>,
    /// Whether the branch was merged, for each worktree of `work` that has, or had, commits on no remote and may not
    /// lose them. Those that were merged are not among its work.
    pub merged: BTreeMap<PathBuf, MergedAt>,
    /// Every other repository in any of the worktrees, with work or without, and each folder of a workspace there.
    pub nested: Vec<Nested>,
    /// Each worktree somewhere else that would lose its clone.
    pub worktrees: BTreeSet<PathBuf>,
    /// Each that is there, and whose work could not be read.
    pub not_read: Vec<Unknown>,
    /// Each that was not found, and may be somewhere that cannot be read.
    pub not_found: Vec<Unknown>,
    /// Each that holds files and lost its `.git`. The files stay.
    pub without_git: BTreeSet<PathBuf>,
    /// What runs in the workspace with an agent that works. Always empty for a worktree or a clone that is no workspace:
    /// there each has to be named, whatever its agent does ([`RemoveCheckoutError::Occupied`]).
    pub working: BTreeSet<Occupant>,
    /// What runs there and may have an agent that works. It has to be agreed to only once that is known, so it is never
    /// here alone.
    pub may_work: BTreeSet<Occupant>,
}

impl fmt::Display for ToGiveUp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let holds = |path: &Path, work: &WorkToLose| format!("`{}` holds {work}", path.display());
        let work = self.work.iter().map(|at| {
            let held = holds(&at.path, &at.work);
            match self.merged.get(&at.path) {
                Some(merged) => format!("{held} ({merged})"),
                None => held,
            }
        });
        let nested = self.nested.iter().map(|it| match &it.work {
            Ok(work) => format!("the git repository {}", holds(&it.path, work)),
            Err(NestedNotKnown::NotRead { reason }) => {
                let path = it.path.display();
                format!("what is in the git repository `{path}` is not known: {reason}")
            }
            Err(NestedNotKnown::IsFolder { workspace }) => format!(
                "the folder `{}` of the workspace `{workspace}` is no git repository, so what is in its files is not \
                 known, and they would go too",
                it.path.display()
            ),
        });
        let worktrees = self.worktrees.iter();
        let worktrees =
            worktrees.map(|path| format!("the worktree `{}` would lose its clone", path.display()));
        let not_read = self.not_read.iter().map(|it| {
            format!(
                "what is in `{}` is not known: {}",
                it.path.display(),
                it.reason
            )
        });
        let not_found = self.not_found.iter().map(|it| {
            format!(
                "nothing was found at `{}`: {}",
                it.path.display(),
                it.reason
            )
        });
        let without_git = self.without_git.iter().map(|path| {
            format!(
                "the `.git` of `{}` is gone, so what is in its files is not known, and they stay",
                path.display()
            )
        });
        let working = self.working.iter();
        let working = working.map(|it| format!("an agent works in `{}`", it.name));
        let may_work = self.may_work.iter();
        let may_work = may_work.map(|it| format!("an agent may be working in `{}`", it.name));
        let each: Vec<_> = work
            .chain(nested)
            .chain(worktrees)
            .chain(not_read)
            .chain(not_found)
            .chain(without_git)
            .chain(working)
            .chain(may_work)
            .collect();
        f.write_str(&each.join("; "))
    }
}

/// Why a worktree was not adopted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AdoptError {
    #[error("no worktree was found at `{}`", path.display())]
    NoWorktree { path: PathBuf },
    /// It may be there: `path` is it, or a directory around it.
    #[error("`{}` cannot be read: {reason}", path.display())]
    NotRead { path: PathBuf, reason: String },
    #[error("`{}` is below the directory of no project", path.display())]
    NoProject { path: PathBuf },
    #[error("`{}` is the workspace `{workspace}` already", path.display())]
    Adopted {
        path: PathBuf,
        workspace: WorkspaceAddress,
    },
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {error}")]
    Unavailable {
        project: ProjectName,
        error: ProjectUnavailable,
    },
    #[error("the directory `{directory}` gives no name of a folder")]
    NoFolderName { directory: String },
    #[error("`{}` gives no name of a workspace: choose one", path.display())]
    NoName { path: PathBuf },
    #[error("the name `{workspace}` is taken, or was once: choose another")]
    NameTaken { workspace: WorkspaceAddress },
    #[error("the branch `{branch}` is the workspace `{workspace}`'s")]
    BranchTaken {
        branch: BranchName,
        workspace: WorkspaceAddress,
    },
    #[error("the workspace was not kept: {error}")]
    NotKept { error: WorkspaceStoreError },
    /// The workspace is there. That what runs in it is part of it is tried again.
    #[error(
        "the workspace `{workspace}` is there, and what runs in it is not part of it yet: {error}"
    )]
    NotEnrolled {
        workspace: WorkspaceAddress,
        error: EnrollError,
    },
}

/// What the workspaces are handed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// This daemon is the hub of `projects`, and of no other. It comes first, and again when one of them is another
    /// one. The same projects again change nothing. Of the projects `elsewhere` the hub is known, and nothing else.
    ProjectsStated {
        projects: Vec<HubProject>,
        elsewhere: BTreeMap<ProjectName, MachineName>,
    },
    /// `project` was removed from the fleet, after [`Workspaces::left_in`] said that nothing holds it back. It comes
    /// before the projects are stated without it.
    ProjectRemoved { project: ProjectName },
    /// The records that [`Output::Drop`] named are gone, or one could not be removed.
    Dropped { project: ProjectName },
    /// What was kept of `project`, or why it could not be read.
    Loaded {
        project: ProjectName,
        loaded: Result<KeptWorkspaces, WorkspaceStoreError>,
    },
    /// A search of `directory` found `checkouts`: every one there, in place of those found before.
    Found {
        directory: PathBuf,
        checkouts: FoundCheckouts,
    },
    /// The worktrees that are in no project, or why they are not known.
    OutsideFound {
        found: Result<Vec<OutsideWorktree>, FindOutsideError>,
    },
    /// Some time went by since the worktrees that are in no project were looked for.
    OutsideDue,
    /// A worktree that is in no project may have come or gone. A search that runs may have passed it.
    OutsideNow,
    /// Somebody began to look at the tree. What a search found before may be hours old, so all of it is searched, and the
    /// tree says that it is until then.
    LookedAt,
    /// Some time went by since the directories were searched.
    SearchDue,
    /// Something in the directories may be another one than a search found, also one that runs now.
    SearchNow,
    /// Somebody asks something, under `id`.
    Asked {
        id: RequestId,
        asked_by: AskedBy,
        request: Request,
    },
    /// The workspace of the request `id` was kept, or was not.
    Saved {
        id: RequestId,
        saved: Result<(), WorkspaceStoreError>,
    },
    /// The clone at `path` was made, with that branch checked out, or was not.
    Cloned {
        path: PathBuf,
        cloned: Result<Option<BranchName>, MakeCloneError>,
    },
    /// The names that the request `id` asked about.
    TakenRead {
        id: RequestId,
        taken: Result<Taken, ReadTakenError>,
    },
    /// What the forges have under the number that the request `id` asked about, by repository.
    LookedUp {
        id: RequestId,
        found: BTreeMap<Repository, LookedUp>,
    },
    /// The pull requests and issues whose titles have the words that the request `id` looked for.
    TitlesFound { id: RequestId, found: FoundTitles },
    /// The branch that the request `id` asked for is in each of its clones, or could not be fetched.
    BranchFetched {
        id: RequestId,
        fetched: Result<(), FetchBranchError>,
    },
    /// The worktrees of the request `id` were made, or not all of them.
    WorktreesMade {
        id: RequestId,
        made: Result<(), WorktreesNotMade>,
    },
    /// The work in each worktree that the request `id` asked about, or why that is not known.
    WorkRead {
        id: RequestId,
        work: Vec<Result<WorkAt, ReadWorktreeError>>,
    },
    /// The work in the clone that the request `id` asked about, or why that is not known.
    CloneRead {
        id: RequestId,
        read: Result<WorkAt, ReadWorktreeError>,
    },
    /// Where the paths that the request `id` asked about really are.
    PathsResolved {
        id: RequestId,
        resolved: BTreeMap<PathBuf, PathBuf>,
    },
    /// What runs in the directory that the request `id` asked about.
    OccupantsRead {
        id: RequestId,
        occupants: Result<BTreeSet<Occupant>, ReadOccupantsError>,
    },
    /// What is part of the workspace that the request `id` asked about, each with what its agent does.
    OccupantsOfRead {
        id: RequestId,
        occupants: Result<BTreeMap<Occupant, AgentIs>, ReadOccupantsError>,
    },
    /// What the request `id` named ended, or something may still run there.
    OccupantsEnded {
        id: RequestId,
        ended: Result<(), EndOccupantsError>,
    },
    /// The clone of the request `id` was removed, or stayed.
    CloneRemoved {
        id: RequestId,
        removed: Result<Option<LeftBehind>, RemoveWorktreeError>,
    },
    /// Whether each branch that the request `id` asked about was merged, by the worktree that has it checked out.
    MergedTold {
        id: RequestId,
        merged: BTreeMap<PathBuf, MergedAt>,
    },
    /// Everything that komrade ran in the workspace of the request `id` ended, or something may still run.
    Vacated {
        id: RequestId,
        vacated: Result<(), VacateError>,
    },
    /// What komrade runs in the workspace of the adoption `id` is part of it now, or that was not kept yet.
    Enrolled {
        id: RequestId,
        enrolled: Result<(), EnrollError>,
    },
    /// The worktrees of the request `id` were removed, but for those in `failed`: each where nothing was found, and
    /// the first that stayed.
    WorktreesRemoved {
        id: RequestId,
        failed: Vec<RemoveWorktreeError>,
        /// The directory that held them, when it was to go and stays.
        left: Option<LeftBehind>,
    },
    /// The record of the request `id` was removed or withdrawn, or was not.
    Forgotten {
        id: RequestId,
        forgotten: Result<(), WorkspaceStoreError>,
    },
}

/// What the edge does after the workspaces were handed an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Read what was kept of `project`, and answer with [`Input::Loaded`].
    Load { project: ProjectName },
    /// Find every worktree in `directory` while everything else goes on, and answer with [`Input::Found`].
    ///
    /// `projects` are the directories of projects in it, itself among them, each of which should be there.
    Search {
        directory: PathBuf,
        projects: Vec<PathBuf>,
    },
    /// Find every worktree that is in no project while everything else goes on, and answer with
    /// [`Input::OutsideFound`].
    SearchOutside,
    /// Keep `workspace`, and answer with [`Input::Saved`].
    Save { id: RequestId, workspace: Workspace },
    /// Clone `url` to `path` while everything else goes on, and answer with [`Input::Cloned`].
    Clone { url: RemoteUrl, path: PathBuf },
    /// Read which names are taken in `clones` and in `folder`, compare each branch of `compare` with the one of
    /// `origin`, and answer with [`Input::TakenRead`].
    ReadTaken {
        id: RequestId,
        clones: Vec<PathBuf>,
        folder: PathBuf,
        compare: BTreeSet<BranchName>,
    },
    /// Ask the forges what has `number` in each of `repositories`, while everything else goes on, and answer with
    /// [`Input::LookedUp`].
    LookUp {
        id: RequestId,
        number: ItemNumber,
        repositories: BTreeSet<Repository>,
        ask: AskForge,
    },
    /// Find the open pull requests and issues of `repositories` whose titles have `words`, while everything else goes
    /// on, and answer with [`Input::TitlesFound`].
    FindTitles {
        id: RequestId,
        words: TitleWords,
        repositories: BTreeSet<Repository>,
        ask: AskForge,
    },
    /// Fetch `branch` into each of `clones` while everything else goes on, and answer with [`Input::BranchFetched`].
    FetchBranch {
        id: RequestId,
        clones: Vec<PathBuf>,
        branch: BranchName,
    },
    /// Make `worktrees`, one after another up to the first that fails, do with those before it what `if_one_fails`
    /// says, and answer with [`Input::WorktreesMade`].
    MakeWorktrees {
        id: RequestId,
        worktrees: Vec<WorktreeToMake>,
        if_one_fails: IfOneFails,
    },
    /// Forget `workspace` as though it was never kept, and answer with [`Input::Forgotten`].
    Withdraw {
        id: RequestId,
        workspace: WorkspaceAddress,
    },
    /// Look at the work in each of `worktrees`, and answer with [`Input::WorkRead`].
    ReadWork {
        id: RequestId,
        worktrees: Vec<PathBuf>,
        /// The directory of their project.
        within: PathBuf,
        /// Every place that a workspace of this machine names.
        places: BTreeMap<PathBuf, WorkspaceAddress>,
    },
    /// Look at what would be lost with the whole clone at `path`, and answer with [`Input::CloneRead`].
    ReadClone {
        id: RequestId,
        path: PathBuf,
        /// The directory of its project.
        within: PathBuf,
        /// Every place that a workspace of this machine names.
        places: BTreeMap<PathBuf, WorkspaceAddress>,
    },
    /// Follow every symbolic link in each of `paths`, and answer with [`Input::PathsResolved`].
    Resolve {
        id: RequestId,
        paths: BTreeSet<PathBuf>,
    },
    /// Read what komrade runs in `directory`, and answer with [`Input::OccupantsRead`].
    ReadOccupants { id: RequestId, directory: PathBuf },
    /// Read what is part of `workspace`, and answer with [`Input::OccupantsRead`].
    ReadOccupantsOf {
        id: RequestId,
        workspace: WorkspaceAddress,
        premises: Premises,
    },
    /// End each of `named` that runs in `directory`, and answer with [`Input::OccupantsEnded`].
    EndOccupants {
        id: RequestId,
        asked_by: AskedBy,
        directory: PathBuf,
        named: BTreeSet<SessionId>,
    },
    /// Remove `clone` whole, and answer with [`Input::CloneRemoved`].
    RemoveClone {
        id: RequestId,
        clone: CloneToRemove,
        /// The directory of its project.
        within: PathBuf,
    },
    /// Forget each of `workspaces`, which stays in its directory, because their `project` was removed, and answer with
    /// [`Input::Dropped`] once each was tried.
    Drop {
        project: ProjectName,
        workspaces: BTreeMap<WorkspaceAddress, ForgottenClone>,
    },
    /// Ask of each of `branches` whether it was merged, all at once, and answer with [`Input::MergedTold`]. Each is
    /// named by the worktree that has it checked out.
    AskMerged {
        id: RequestId,
        branches: BTreeMap<PathBuf, BranchAt>,
    },
    /// Have what komrade runs in `directory` be part of `workspace`, and answer with [`Input::Enrolled`].
    Enroll {
        id: RequestId,
        workspace: WorkspaceAddress,
        directory: PathBuf,
    },
    /// End everything that komrade runs in `workspace`, which has `premises`, unless something is there that `may_end`
    /// leaves out, and answer with [`Input::Vacated`].
    Vacate {
        id: RequestId,
        asked_by: AskedBy,
        workspace: WorkspaceAddress,
        premises: Premises,
        may_end: MayEnd,
        caller: Option<Caller>,
    },
    /// Remove `worktrees`, one after another up to the first that stays, then `directory_above` when nothing is left
    /// in it, and answer with [`Input::WorktreesRemoved`]. One that [is only forgotten] holds up no other.
    ///
    /// [is only forgotten]: RemoveWorktreeError::is_only_forgotten
    RemoveWorktrees {
        id: RequestId,
        worktrees: Vec<WorktreeToRemove>,
        /// The directory of their project.
        within: PathBuf,
        /// The directory that held them, when the workspace has one above its worktrees.
        directory_above: Option<PathBuf>,
    },
    /// Remove the record of `workspace` but for its name, and answer with [`Input::Forgotten`].
    Forget {
        id: RequestId,
        workspace: WorkspaceAddress,
    },
    /// Hand on an event.
    Emit(WorkspacesEvent),
    /// Answer the request `id`.
    Answer { id: RequestId, answer: Answer },
}

/// How a workspace came to its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placed {
    /// It was started: its worktrees are made next.
    Started,
    /// A worktree that was there was adopted as it.
    Adopted,
}

/// What happened to a workspace, and what is known of all of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspacesEvent {
    /// A workspace has its name and its machine, for good.
    WorkspacePlaced {
        workspace: Workspace,
        how: Placed,
        asked_by: AskedBy,
    },
    /// Its worktrees were not made after all. Nothing of it is left, and its name is free again.
    WorkspaceWithdrawn { workspace: Workspace },
    /// Its worktrees are gone, and its record stays.
    WorkspaceArchived {
        workspace: Workspace,
        asked_by: AskedBy,
    },
    /// It is gone, and its name is never used again.
    WorkspaceRemoved {
        workspace: Workspace,
        asked_by: AskedBy,
    },
    /// A worktree or a whole clone that was no workspace is gone from `path`.
    CheckoutRemoved { path: PathBuf },
    /// What is known of every project is `tree` now. It comes before what else followed from the same input.
    ///
    /// It is whole, so one that is missed is made up for by the next. Each has a later `as_of` than the one before.
    TreeStated { tree: Tree, as_of: DateTime<Utc> },
}

impl Workspaces {
    /// The workspaces of a daemon on `this_machine`, which has heard of no project yet, and calls the branches it
    /// makes as `naming` says.
    pub fn new(this_machine: MachineName, naming: BranchNaming) -> Self {
        Self {
            this_machine,
            naming,
            projects: BTreeMap::new(),
            elsewhere: BTreeMap::new(),
            found: FoundCheckouts::default(),
            outside: Outside::NotLookedFor,
            searches: BTreeMap::new(),
            renewed: BTreeSet::new(),
            looked_for: Vec::new(),
            was_looked_for: BTreeSet::new(),
            pending: None,
            waiting: VecDeque::new(),
            proposing: BTreeMap::new(),
            looking_up: BTreeMap::new(),
            remembered: None,
            finding_titles: BTreeMap::new(),
            titles_said: None,
            fetching: BTreeMap::new(),
            was_fetched: BTreeSet::new(),
            cloning: BTreeMap::new(),
            held: Vec::new(),
            last_tries: BTreeMap::new(),
            asked_by: BTreeMap::new(),
            asked_about: BTreeMap::new(),
            not_finished: BTreeMap::new(),
            to_put_right: BTreeMap::new(),
            dropping: BTreeSet::new(),
            stated: None,
        }
    }

    /// The workspaces of `project`, by their addresses. None are known until they were read.
    pub fn of_project(&self, project: &ProjectName) -> impl Iterator<Item = &Workspace> {
        self.projects
            .get(project)
            .and_then(Project::loaded)
            .into_iter()
            .flat_map(BTreeMap::values)
    }

    /// The worktrees below the directory of a project that no workspace has, in the order they were found.
    /// Those of a project whose workspaces are not known are not listed: one of them may be a workspace.
    pub fn discovered(&self) -> impl Iterator<Item = Discovered> {
        self.found.worktrees.iter().filter_map(|worktree| {
            let (name, project, directory) = self.project_at(&worktree.path)?;
            project.loaded()?;
            if worktree.kind == WorktreeKind::HalfMade || self.owner_at(&worktree.path).is_some() {
                return None;
            }
            Some(Discovered {
                worktree: worktree.clone(),
                project: name.clone(),
                proposed: project
                    .workspace_before(&worktree.path)
                    .map(|(address, _)| address.clone())
                    .or_else(|| address(name, &worktree.path, &directory, None).ok()),
            })
        })
    }

    /// The same workspaces, which also look for the worktrees that are in no project ([`Output::SearchOutside`]).
    ///
    /// It leaves with `[projects]` of the user's config.
    #[must_use]
    pub fn looking_outside(mut self) -> Self {
        self.outside = Outside::before();
        self
    }

    /// The worktrees below the directory of no project: they cannot be adopted. One that a project got around it since
    /// is among them until that was searched and what it keeps is known, so that it is always listed somewhere.
    pub fn outside(&self) -> impl Iterator<Item = OutsideWorktree> {
        let searched = self.found.worktrees.iter().map(|worktree| OutsideWorktree {
            worktree: worktree.clone(),
            configured_project: None,
        });
        let is_in_none = |it: &OutsideWorktree| self.project_at(&it.worktree.path).is_none();
        let outside = self.outside.found().iter().filter(move |it| {
            is_in_none(it)
                || self.outside.is_held(&it.worktree.path) && !self.is_listed_in(&it.worktree.path)
        });
        outside
            .cloned()
            .chain(searched.filter(is_in_none))
            .filter(|it| it.worktree.kind != WorktreeKind::HalfMade)
    }

    /// Takes one input, at the moment `now`, and returns everything that follows from it.
    pub fn handle(&mut self, input: Input, now: DateTime<Utc>) -> Vec<Output> {
        let mut outputs = self.decide(input, now);
        self.note_unfinished(&outputs);
        if let Some(stated) = self.state(now) {
            outputs.insert(0, stated);
        }
        outputs
    }

    /// Who asked for the request `id`, which is not answered yet.
    fn who_asked(&self, id: RequestId) -> AskedBy {
        self.asked_by.get(&id).cloned().unwrap_or_else(|| {
            tracing::warn!(request = ?id, "a request goes on that was answered or never asked, so who asked is not known");
            AskedBy::Nobody
        })
    }

    fn decide(&mut self, input: Input, now: DateTime<Utc>) -> Vec<Output> {
        let mut outputs = match input {
            Input::ProjectsStated {
                projects,
                elsewhere,
            } => {
                self.elsewhere = elsewhere;
                self.projects_stated(projects)
            }
            Input::ProjectRemoved { project } => self.project_removed(&project),
            Input::Dropped { project } => self.dropped(&project),
            Input::Loaded { project, loaded } => {
                self.loaded(&project, loaded);
                Vec::new()
            }
            Input::Found {
                directory,
                checkouts,
            } => self.found(&directory, checkouts),
            Input::OutsideFound { found } => self.outside_found(found).into_iter().collect(),
            Input::OutsideDue => self.search_outside().into_iter().collect(),
            Input::OutsideNow => {
                self.outside.outdate();
                self.search_outside().into_iter().collect()
            }
            Input::LookedAt => self.looked_at(),
            Input::SearchDue => {
                self.finish_what_was_left_to_git();
                self.look_again()
            }
            Input::SearchNow => {
                self.outdate_all();
                self.search_all()
            }
            Input::Asked {
                id,
                asked_by,
                request,
            } => {
                self.asked_by.insert(id, asked_by);
                match self.by_name(request) {
                    Request::Propose(asked) => vec![self.propose(id, asked, now)],
                    Request::ListBranches(asked) => vec![self.list_branches(id, asked)],
                    request => {
                        if let Request::Finish { workspace } = &request {
                            let last = match self.last_tries.get(workspace) {
                                Some(
                                    LastTry::MetGit
                                    | LastTry::IsDue
                                    | LastTry::GoesOn
                                    | LastTry::MetNotLoaded {
                                        again: Tried::AfterGit,
                                    },
                                ) => LastTry::GoesOn,
                                None
                                | Some(
                                    LastTry::Begun
                                    | LastTry::MetNotLoaded {
                                        again: Tried::AsAsked | Tried::Again,
                                    },
                                ) => LastTry::Begun,
                            };
                            self.tried_last(workspace, last);
                        }
                        self.waiting.push_back((id, request));
                        Vec::new()
                    }
                }
            }
            Input::Saved { id, saved } => self.saved(id, saved),
            Input::Cloned { path, cloned } => self.cloned(&path, cloned),
            Input::TakenRead { id, taken } => self.taken_read(id, taken, now),
            Input::LookedUp { id, found } => self.looked_up(id, found, now),
            Input::TitlesFound { id, found } => self.titles_found(id, found, now),
            Input::BranchFetched { id, fetched } => self.branch_fetched(id, fetched),
            Input::WorktreesMade { id, made } => self.worktrees_made(id, made),
            Input::WorkRead { id, work } => self.work_read(id, work),
            Input::CloneRead { id, read } => self.clone_read(id, read),
            Input::PathsResolved { id, resolved } => self.paths_resolved(id, &resolved),
            Input::OccupantsRead { id, occupants } => self.occupants_read(id, occupants),
            Input::OccupantsOfRead { id, occupants } => self.occupants_of_read(id, occupants, now),
            Input::OccupantsEnded { id, ended } => self.occupants_ended(id, ended),
            Input::CloneRemoved { id, removed } => self.clone_removed(id, removed),
            Input::MergedTold { id, merged } => self.merged_told(id, merged),
            Input::Enrolled { id, enrolled } => self.enrolled(id, enrolled),
            Input::Vacated { id, vacated } => self.vacated(id, vacated),
            Input::WorktreesRemoved { id, failed, left } => {
                self.worktrees_removed(id, failed, left)
            }
            Input::Forgotten { id, forgotten } => self.forgotten(id, forgotten),
        };
        while self.pending.is_none() {
            let Some((id, request)) = self.waiting.pop_front() else {
                break;
            };
            let request = self.by_name(request);
            if let Request::Adopt { path, .. } | Request::Remove { path, .. } = &request
                && let Some(searching) = self.look_for(id, path, &request)
            {
                outputs.extend(searching);
                continue;
            }
            let output = match request {
                Request::Adopt { path, name } => match self.adopt(&path, name, now) {
                    Ok(workspace) => self.wait(
                        id,
                        Step::Adopting(workspace.clone()),
                        Output::Save { id, workspace },
                    ),
                    Err(error) => Output::Answer {
                        id,
                        answer: Answer::Adopted(Err(error)),
                    },
                },
                Request::Start(asked) => {
                    outputs.extend(self.start(id, asked));
                    continue;
                }
                Request::Propose(asked) => self.propose(id, asked, now),
                Request::ListBranches(asked) => self.list_branches(id, asked),
                Request::AddRepository(asked) => {
                    outputs.extend(self.add_repository(id, asked));
                    continue;
                }
                Request::End {
                    workspace,
                    how,
                    consent,
                    caller,
                } => {
                    match self.ending(&workspace, how, consent) {
                        Ok(mut ending) => {
                            ending.caller = caller;
                            self.asked_about.insert(id, workspace);
                            self.read_work(id, ending)
                        }
                        // Nothing was tried, so an end that was cut off stays as it was asked for.
                        Err(error) => not_ended(id, error),
                    }
                }
                Request::Finish { workspace } => {
                    outputs.extend(self.finish(id, workspace));
                    continue;
                }
                Request::Rename { workspace, title } => self.rename(id, &workspace, &title),
                Request::Forget { workspace } => self.forget(id, workspace),
                Request::Remove {
                    path,
                    what,
                    lose_work,
                    end,
                } => match self.removing(path, what, lose_work, end) {
                    Ok(removing) => self.read_checkout(id, removing),
                    Err(error) => not_removed(id, error),
                },
            };
            outputs.push(output);
        }
        outputs
    }

    /// Has the request `id` wait in `step` for the answer to `output`.
    fn wait(&mut self, id: RequestId, step: Step, output: Output) -> Output {
        self.pending = Some(Pending { id, step });
        output
    }

    /// The step that the request `id` waits in, which ends with this.
    fn take_step(&mut self, id: RequestId) -> Option<Step> {
        self.pending
            .take_if(|pending| pending.id == id)
            .map(|pending| pending.step)
    }

    /// Looks at the work in the worktrees of `ending`.
    fn read_work(&mut self, id: RequestId, mut ending: Ending) -> Output {
        ending.not_loaded = self.not_loaded().collect();
        ending.declared = self.declared();
        let worktrees = ending.worktrees.clone();
        let within = ending.within.clone();
        let output = Output::ReadWork {
            id,
            worktrees,
            within,
            places: self.claimed().places(),
        };
        self.wait(id, Step::Reading(ending), output)
    }

    fn project_stated(&mut self, stated: HubProject) -> Option<Output> {
        let searched = Searched::before(stated.directory.as_deref());
        if let Some(known) = self.projects.get_mut(&stated.name) {
            if known.stated.directory != stated.directory {
                known.take_searched(searched);
                known.is_cleared = false;
            }
            known.stated = stated;
            return None;
        }
        let name = stated.name.clone();
        let mut project = Project {
            stated,
            searched: Searched::NotYet,
            found_all: FoundAll::NotYet,
            is_cleared: false,
            kept: Kept::Loading,
            is_read_again: false,
        };
        project.take_searched(searched);
        self.projects.insert(name.clone(), project);
        let is_read_later = self.dropping.contains(&name);
        (!is_read_later).then_some(Output::Load { project: name })
    }

    /// Asks once more for what was kept of each project that could not be read, unless that is on its way. Until it is
    /// read, the project stays unavailable.
    fn read_again(&mut self) -> Vec<Output> {
        let mut outputs = Vec::new();
        for (name, project) in &mut self.projects {
            if matches!(project.kept, Kept::Unavailable { .. }) && !project.is_read_again {
                project.is_read_again = true;
                outputs.push(Output::Load {
                    project: name.clone(),
                });
            }
        }
        outputs
    }

    fn loaded(&mut self, name: &ProjectName, loaded: Result<KeptWorkspaces, WorkspaceStoreError>) {
        let Some(project) = self.projects.get_mut(name) else {
            return;
        };
        project.is_read_again = false;
        // What came before is what this daemon has kept since: a second answer says nothing new.
        if project.loaded().is_some() {
            return;
        }
        project.kept = match loaded {
            Ok(kept) => {
                let mut workspaces: BTreeMap<_, _> = kept
                    .workspaces
                    .into_iter()
                    .map(|workspace| (workspace.parts().address.clone(), workspace))
                    .collect();
                for removed in &kept.retired {
                    leave_children(&mut workspaces, removed);
                }
                let mut retired = kept.retired;
                let mut unreadable = BTreeMap::new();
                for it in kept.unreadable {
                    retired.insert(it.address.clone());
                    let directory = it
                        .directory
                        .unwrap_or_else(|| WorkspaceDir::proposed(&it.address));
                    let reason = it.reason;
                    unreadable.insert(it.address, Unreadable { directory, reason });
                }
                Kept::Loaded {
                    workspaces,
                    retired,
                    forgotten: kept.forgotten,
                    unreadable,
                }
            }
            Err(error) => {
                let now = Kept::Unavailable {
                    error: error.clone(),
                };
                // It is read again and again, and is in the log once.
                if project.kept != now {
                    tracing::error!(project = %name, %error, "the workspaces of the project are not known");
                }
                now
            }
        };
        self.settle_empty();
    }

    fn saved(&mut self, id: RequestId, saved: Result<(), WorkspaceStoreError>) -> Vec<Output> {
        match (self.take_step(id), saved) {
            (Some(Step::Adopting(workspace)), Ok(())) => {
                self.keep(&workspace);
                let placed = Output::Emit(WorkspacesEvent::WorkspacePlaced {
                    workspace: workspace.clone(),
                    how: Placed::Adopted,
                    asked_by: self.who_asked(id),
                });
                let Some(directory) = self.listed(&workspace).directory else {
                    // Its project lost its directory since it was asked.
                    return vec![placed, adopted(id, workspace)];
                };
                let output = Output::Enroll {
                    id,
                    workspace: workspace.parts().address.clone(),
                    directory,
                };
                vec![placed, self.wait(id, Step::Enrolling(workspace), output)]
            }
            (Some(Step::Adopting(_)), Err(error)) => vec![Output::Answer {
                id,
                answer: Answer::Adopted(Err(AdoptError::NotKept { error })),
            }],
            (Some(Step::Placing(making)), Ok(())) => self.placed(id, making),
            (Some(Step::Placing(_)), Err(error)) => {
                vec![not_started(id, StartWorkspaceError::NotKept { error })]
            }
            (Some(Step::Extending(making)), Ok(())) => {
                self.keep(&making.workspace);
                vec![self.make(id, making)]
            }
            (Some(Step::Extending(making)), Err(error)) => {
                let error = StartWorkspaceError::NotKept { error };
                vec![not_made(id, &making.workspace, error)]
            }
            (
                Some(Step::LeavingOut {
                    workspace,
                    repository,
                    error,
                }),
                saved,
            ) => vec![self.left_out(id, workspace, repository, error, saved)],
            (Some(Step::Settling { workspace, before }), Ok(())) => {
                self.keep(&workspace);
                if let Some(Unfinished::Adding { .. }) = before.parts().unfinished {
                    return vec![Output::Answer {
                        id,
                        answer: Answer::RepositoryAdded(Ok(workspace)),
                    }];
                }
                vec![Output::Answer {
                    id,
                    answer: Answer::Started(Ok(workspace)),
                }]
            }
            (Some(Step::Settling { before, .. }), Err(error)) => {
                let error = StartWorkspaceError::MadeNotKept {
                    workspace: before.parts().address.clone(),
                    error,
                };
                vec![not_made(id, &before, error)]
            }
            (Some(Step::Renaming(workspace)), saved) => {
                vec![self.rename_kept(id, workspace, saved)]
            }
            (Some(Step::Archiving(ending)), Ok(())) => {
                self.keep(&ending.workspace);
                vec![
                    Output::Emit(WorkspacesEvent::WorkspaceArchived {
                        workspace: ending.workspace.clone(),
                        asked_by: self.who_asked(id),
                    }),
                    ended(id, ending),
                ]
            }
            (Some(Step::Archiving(ending)), Err(error)) => {
                let workspace = ending.workspace.into_parts().address;
                let error = EndWorkspaceError::NotKept {
                    workspace: workspace.clone(),
                    error,
                };
                vec![self.give_up(id, &workspace, error)]
            }
            (Some(Step::Marking(marked)), Ok(())) => {
                let ending = &marked.ending;
                self.to_put_right.remove(&ending.workspace.parts().address);
                self.keep(&ending.workspace);
                self.not_finished.remove(&ending.workspace.parts().address);
                let output = Output::Vacate {
                    id,
                    asked_by: self.who_asked(id),
                    workspace: ending.workspace.parts().address.clone(),
                    premises: ending.premises(),
                    may_end: ending.may_end(),
                    caller: ending.caller.clone(),
                };
                vec![self.wait(id, Step::Vacating(marked), output)]
            }
            (Some(Step::Marking(marked)), Err(error)) => {
                let workspace = marked.before.into_parts().address;
                let error = EndWorkspaceError::NotKept {
                    workspace: workspace.clone(),
                    error,
                };
                vec![self.give_up(id, &workspace, error)]
            }
            (Some(Step::PuttingRight { right, error, .. }), Ok(())) => {
                self.to_put_right.remove(&right.parts().address);
                self.keep(&right);
                vec![self.refused(id, *error)]
            }
            (
                Some(Step::PuttingRight {
                    right,
                    otherwise,
                    error,
                }),
                Err(WorkspaceStoreError { reason }),
            ) => {
                self.keep(&otherwise);
                let workspace = right.parts().address.clone();
                self.to_put_right.insert(workspace.clone(), right);
                let error = EndWorkspaceError::NotTakenBack {
                    workspace,
                    error,
                    reason,
                };
                vec![not_ended(id, error)]
            }
            (step, _) => self.not_now(id, step),
        }
    }

    fn work_read(
        &mut self,
        id: RequestId,
        work: Vec<Result<WorkAt, ReadWorktreeError>>,
    ) -> Vec<Output> {
        let mut ending = match self.take_step(id) {
            Some(Step::Reading(ending)) => ending,
            Some(Step::ReadingCheckout(removing)) if removing.what == WhatToRemove::Worktree => {
                let read = work.into_iter().next();
                return vec![self.checkout_read(id, removing, read)];
            }
            step => return self.not_now(id, step),
        };
        let workspace = ending.workspace.parts().address.clone();
        let mut known = Vec::new();
        let (mut not_read, mut not_found) = (Vec::new(), Vec::new());
        let mut without_git = BTreeSet::new();
        let (mut nested, mut worktrees) = (Vec::new(), BTreeSet::new());
        for read in work {
            match read {
                Ok(mut at) => {
                    nested.append(&mut at.nested);
                    worktrees.append(&mut at.worktrees);
                    known.push(at);
                }
                Err(ReadWorktreeError::NothingFound { path, reason }) => {
                    not_found.push(Unknown { path, reason });
                }
                Err(ReadWorktreeError::WithoutGit { path }) => {
                    without_git.insert(path);
                }
                Err(ReadWorktreeError::NotRead {
                    path,
                    reason,
                    nested: found,
                    worktrees: elsewhere,
                }) => {
                    nested.extend(found);
                    worktrees.extend(elsewhere);
                    not_read.push(Unknown { path, reason });
                }
                Err(ReadWorktreeError::Stays { path, reason }) => {
                    let error = EndWorkspaceError::WorktreeLeft {
                        workspace: workspace.clone(),
                        error: Box::new(RemoveWorktreeError::NotRemoved { path, reason }),
                        left: Vec::new(),
                    };
                    return vec![self.give_up(id, &workspace, error)];
                }
            }
        }
        // Much may have happened there since an end was cut off, and what cannot be read now may be somebody's.
        let is_known =
            not_read.is_empty() && known.iter().all(|at| is_still_of(&ending.workspace, at));
        if ending.tried != Tried::AsAsked && !is_known {
            ending.consent.lose_work.clear();
        }
        let looked = Looked {
            known,
            nested,
            worktrees,
            not_read,
            not_found,
            without_git,
        };
        let mut paths = looked.worktrees.clone();
        if !paths.is_empty() {
            paths.extend(self.places().map(|place| place.path));
        }
        if !ending.not_loaded.is_empty() {
            paths.extend(ending.not_loaded.iter().map(|it| it.directory.clone()));
            paths.extend(ending.worktrees.iter().cloned());
        }
        if paths.is_empty() {
            return self.go_on_ending(id, ending, looked, &BTreeMap::new());
        }
        let output = Output::Resolve { id, paths };
        vec![self.wait(id, Step::Resolving(ending, looked), output)]
    }

    /// Goes on when no other workspace would go, or lose its clone, by where each worktree really is.
    fn go_on_ending(
        &mut self,
        id: RequestId,
        ending: Ending,
        looked: Looked,
        resolved: &BTreeMap<PathBuf, PathBuf>,
    ) -> Vec<Output> {
        let workspace = &ending.workspace.parts().address;
        match near_not_loaded(&ending, resolved) {
            Ok(None) => {}
            Ok(Some(it)) => {
                let error = not_ready_to_end(&it.project, it.why.clone());
                return vec![match (ending.tried, &it.why) {
                    (Tried::Again | Tried::AfterGit, NotReady::Reading) => {
                        // Nothing else speaks against it, so it stands that its work may be lost.
                        let again = ending.tried;
                        self.tried_last(workspace, LastTry::MetNotLoaded { again });
                        self.refused(id, error)
                    }
                    (Tried::AsAsked, _) | (_, NotReady::Unavailable { .. }) => {
                        self.give_up(id, workspace, error)
                    }
                }];
            }
            Err(error) => return vec![self.give_up(id, workspace, error)],
        }
        if let Err(error) = self.holds_no_workspace(&ending, &looked, resolved) {
            return vec![self.give_up(id, &ending.workspace.parts().address, error)];
        }
        let (branches, merged) = to_ask(&looked.known, &ending.consent);
        if branches.is_empty() {
            return vec![self.read_occupants_of(id, ending, looked, merged)];
        }
        let output = Output::AskMerged { id, branches };
        vec![self.wait(id, Step::Asking(ending, looked), output)]
    }

    /// Whether no other workspace would go with the one of `ending`, or lose its clone.
    fn holds_no_workspace(
        &self,
        ending: &Ending,
        looked: &Looked,
        resolved: &BTreeMap<PathBuf, PathBuf>,
    ) -> Result<(), EndWorkspaceError> {
        let workspace = &ending.workspace.parts().address;
        let holds = |other: &WorkspaceAddress, path: &Path| EndWorkspaceError::HoldsWorkspace {
            workspace: workspace.clone(),
            nested: Box::new(other.clone()),
            path: path.into(),
        };
        // A folder is no worktree any more. It goes when I agree to that, as work does.
        let mut nested = looked.nested.iter().filter(|it| !it.is_folder());
        let in_it = nested.find_map(|it| {
            let other = self.owner_at(&it.path)?;
            (other != workspace).then(|| holds(other, &it.path))
        });
        if let Some(error) = in_it {
            return Err(error);
        }
        let real = |path: &Path| really_at(workspace, path, resolved);
        for worktree in &looked.worktrees {
            let at = real(worktree)?;
            for place in self.places().filter(|place| place.workspace != workspace) {
                if place.has(real(&place.path)?, at) {
                    return Err(holds(place.workspace, worktree));
                }
            }
        }
        let holds_any = !looked.nested.is_empty() || !looked.worktrees.is_empty();
        // What was cut off agrees to none of these, so it is refused below, and tried again once all is known.
        if ending.tried == Tried::AsAsked
            && holds_any
            && let Some(it) = self.not_loaded().next()
        {
            return Err(not_ready_to_end(&it.project, it.why));
        }
        Ok(())
    }

    fn merged_told(&mut self, id: RequestId, told: BTreeMap<PathBuf, MergedAt>) -> Vec<Output> {
        match self.take_step(id) {
            Some(Step::Asking(ending, looked)) => {
                let (_, mut merged) = to_ask(&looked.known, &ending.consent);
                merged.extend(told);
                vec![self.read_occupants_of(id, ending, looked, merged)]
            }
            Some(Step::AskingCheckout(removing, looked)) => {
                let (_, mut merged) = to_ask(&looked.known, &removing.consent());
                merged.extend(told);
                vec![self.decide_removal(id, removing, looked, merged)]
            }
            step => self.not_now(id, step),
        }
    }

    /// Reads what runs in the workspace of `ending`: last, because an agent may start to work at any time.
    fn read_occupants_of(
        &mut self,
        id: RequestId,
        ending: Ending,
        looked: Looked,
        merged: BTreeMap<PathBuf, MergedAt>,
    ) -> Output {
        let workspace = ending.workspace.parts().address.clone();
        let output = Output::ReadOccupantsOf {
            id,
            workspace,
            premises: ending.premises(),
        };
        self.wait(id, Step::Counting(ending, looked, merged), output)
    }

    fn occupants_of_read(
        &mut self,
        id: RequestId,
        occupants: Result<BTreeMap<Occupant, AgentIs>, ReadOccupantsError>,
        now: DateTime<Utc>,
    ) -> Vec<Output> {
        match self.take_step(id) {
            Some(Step::Counting(ending, looked, merged)) => {
                vec![self.decide_end(id, ending, looked, merged, occupants, now)]
            }
            step => self.not_now(id, step),
        }
    }

    /// Goes on with the end when everything that it would lose or cut off was agreed to, and refuses it otherwise.
    fn decide_end(
        &mut self,
        id: RequestId,
        mut ending: Ending,
        looked: Looked,
        mut merged: BTreeMap<PathBuf, MergedAt>,
        occupants: Result<BTreeMap<Occupant, AgentIs>, ReadOccupantsError>,
        now: DateTime<Utc>,
    ) -> Output {
        let workspace = ending.workspace.parts().address.clone();
        if let Err(error) = self.nothing_declared_since(&ending) {
            return self.give_up(id, &workspace, error);
        }
        let occupants = match occupants {
            Ok(occupants) => occupants,
            Err(error) => {
                let error = EndWorkspaceError::OccupantsNotRead {
                    workspace: workspace.clone(),
                    error,
                };
                return self.give_up(id, &workspace, error);
            }
        };
        let whose_agent = |is: AgentIs| {
            let occupants = occupants.iter().filter(move |(_, agent)| **agent == is);
            occupants.map(|(it, _)| it.clone()).collect::<BTreeSet<_>>()
        };
        let working = whose_agent(AgentIs::Working);
        let may_end = working
            .iter()
            .all(|it| ending.consent.end_sessions.contains(&it.id));
        let Looked {
            mut known,
            nested,
            worktrees,
            not_read,
            not_found,
            without_git,
        } = looked;
        let is_of_others = |path: &&PathBuf| !ending.worktrees.contains(path);
        let of_others = worktrees.iter().filter(is_of_others).cloned();
        let of_others: BTreeSet<_> = of_others.collect();
        ending.merged.extend(take_out_merged(&mut known, &merged));
        let found_again = known
            .iter()
            .find(|at| {
                at.is_there
                    && ending.consent.forget.contains(&at.path)
                    && !ending.consent.lose_work.contains(&at.path)
            })
            .map(|at| at.path.clone());
        known.retain(|at| !at.work.is_none());
        let mut to_lose = known
            .iter()
            .map(|at| &at.path)
            .chain(nested.iter().map(|it| &it.path))
            .chain(&of_others)
            .chain(not_read.iter().map(|it| &it.path));
        let is_agreed_to = to_lose.all(|path| ending.consent.lose_work.contains(path))
            && ending.is_to_forget(&not_found, &without_git)
            && may_end;
        merged.retain(|path, _| known.iter().any(|at| at.path == *path));
        let gives_up = ToGiveUp {
            work: known,
            merged,
            nested,
            worktrees: of_others,
            not_read,
            not_found,
            without_git,
            working,
            may_work: whose_agent(AgentIs::NotKnown),
        };
        let error = if !is_agreed_to {
            EndWorkspaceError::ConsentNeeded {
                workspace: workspace.clone(),
                to_give_up: Box::new(gives_up),
                unfinished: None,
            }
        } else if ending.tried == Tried::AfterGit && !occupants.is_empty() {
            EndWorkspaceError::Occupied {
                workspace: workspace.clone(),
                error: VacateError::came_since(&occupants.into_keys().collect()),
            }
        } else if let Some(path) = found_again {
            EndWorkspaceError::FoundAgain {
                workspace: workspace.clone(),
                path,
            }
        } else {
            ending.losing_clone = worktrees;
            ending.forget(gives_up.not_found.clone(), gives_up.without_git.clone());
            return self.mark(id, ending, gives_up, now);
        };
        self.give_up(id, &workspace, error)
    }

    /// Whether no project was declared since it was looked at what is in the worktrees of `ending`.
    fn nothing_declared_since(&self, ending: &Ending) -> Result<(), EndWorkspaceError> {
        self.declared_since(&ending.declared).map_err(|reason| {
            let path = ending.worktrees.first().unwrap_or(&ending.within).clone();
            EndWorkspaceError::WorktreeLeft {
                workspace: ending.workspace.parts().address.clone(),
                error: Box::new(RemoveWorktreeError::NotRemoved { path, reason }),
                left: Vec::new(),
            }
        })
    }

    /// Keeps how the last try of `workspace` went.
    fn tried_last(&mut self, workspace: &WorkspaceAddress, last: LastTry) {
        self.last_tries.insert(workspace.clone(), last);
    }

    /// The answer that `workspace` did not end. That its work may be lost was said for this once: when it is kept, it is
    /// taken back first, because the work there may be another one when the end is tried again. What could not be put
    /// right before is tried once more.
    fn give_up(
        &mut self,
        id: RequestId,
        workspace: &WorkspaceAddress,
        error: EndWorkspaceError,
    ) -> Output {
        let kept = self
            .kept(workspace)
            .filter(|kept| kept.parts().machine == self.this_machine);
        let Some(kept) = kept.cloned() else {
            return self.refused(id, error);
        };
        let otherwise = kept.clone().losing_no_more();
        let right = match self.to_put_right.get(workspace) {
            Some(right) => kept.with_end_of(right),
            None if kept.may_lose_work() => otherwise.clone(),
            None => return self.refused(id, error),
        };
        self.put_right(id, right, otherwise, error)
    }

    /// The answer that the workspace of `marked` did not end, when nothing of it did: it is kept as it was before, so
    /// that no later start of the daemon ends it. An end that was unfinished before stays unfinished.
    fn take_mark_back(
        &mut self,
        id: RequestId,
        marked: Marked,
        error: EndWorkspaceError,
    ) -> Output {
        let before = marked.before.losing_no_more();
        let marked = marked.ending.workspace;
        if before == marked {
            return self.refused(id, error);
        }
        self.put_right(id, before, marked.losing_no_more(), error)
    }

    fn put_right(
        &mut self,
        id: RequestId,
        right: Workspace,
        otherwise: Workspace,
        error: EndWorkspaceError,
    ) -> Output {
        let output = Output::Save {
            id,
            workspace: right.clone(),
        };
        let step = Step::PuttingRight {
            right,
            otherwise,
            error: Box::new(error),
        };
        self.wait(id, step, output)
    }

    /// The answer that a workspace did not end because of `error`, now that it is held as it stays.
    fn refused(&self, id: RequestId, mut error: EndWorkspaceError) -> Output {
        if let EndWorkspaceError::ConsentNeeded {
            workspace,
            unfinished,
            ..
        } = &mut error
        {
            *unfinished = self.kept(workspace).and_then(Workspace::how_it_ends);
        }
        not_ended(id, error)
    }

    /// Keeps that the workspace of `ending` goes, before anything of it does.
    fn mark(
        &mut self,
        id: RequestId,
        mut ending: Ending,
        gives_up: ToGiveUp,
        now: DateTime<Utc>,
    ) -> Output {
        // The disk may still say of an earlier end what was to be taken back.
        if let Some(right) = self.to_put_right.get(&ending.workspace.parts().address) {
            ending.workspace = ending.workspace.with_end_of(right);
        }
        let before = ending.workspace.clone();
        let if_work_is_lost = ending.if_work_is_lost();
        ending.workspace.end(ending.how, if_work_is_lost, now);
        let workspace = ending.workspace.clone();
        self.tried_last(&workspace.parts().address, LastTry::Begun);
        let marked = Marked {
            ending,
            before,
            gives_up,
        };
        self.wait(id, Step::Marking(marked), Output::Save { id, workspace })
    }

    /// Answers an adoption, once what runs in the workspace is part of it.
    fn enrolled(&mut self, id: RequestId, enrolled: Result<(), EnrollError>) -> Vec<Output> {
        match (self.take_step(id), enrolled) {
            (Some(Step::Enrolling(workspace)), Ok(())) => vec![adopted(id, workspace)],
            (Some(Step::Enrolling(workspace)), Err(error)) => vec![Output::Answer {
                id,
                answer: Answer::Adopted(Err(AdoptError::NotEnrolled {
                    workspace: workspace.into_parts().address,
                    error,
                })),
            }],
            (step, _) => self.not_now(id, step),
        }
    }

    /// Removes the worktrees, once nothing that komrade ran in them does any more.
    fn vacated(&mut self, id: RequestId, vacated: Result<(), VacateError>) -> Vec<Output> {
        let mut marked = match self.take_step(id) {
            Some(Step::Vacating(marked)) => marked,
            step => return self.not_now(id, step),
        };
        let workspace = marked.before.parts().address.clone();
        match vacated {
            Ok(()) => {}
            Err(VacateError::HeldBack { working }) => {
                let mut to_give_up = std::mem::take(&mut marked.gives_up);
                let is_known = |it: &Occupant| working.iter().any(|works| works.id == it.id);
                to_give_up.may_work.retain(|it| !is_known(it));
                to_give_up.working.extend(working);
                let error = EndWorkspaceError::ConsentNeeded {
                    workspace,
                    to_give_up: Box::new(to_give_up),
                    unfinished: None,
                };
                return vec![self.take_mark_back(id, marked, error)];
            }
            Err(error @ VacateError::NothingEnded { .. }) => {
                let error = EndWorkspaceError::Occupied { workspace, error };
                return vec![self.take_mark_back(id, marked, error)];
            }
            Err(error @ VacateError::NotAllEnded { .. }) => {
                let error = EndWorkspaceError::Occupied {
                    workspace: workspace.clone(),
                    error,
                };
                return vec![self.give_up(id, &workspace, error)];
            }
        }
        let ending = marked.ending;
        if let Err(error) = self.nothing_declared_since(&ending) {
            return vec![self.give_up(id, &workspace, error)];
        }
        let output = Output::RemoveWorktrees {
            id,
            worktrees: ending.to_remove(),
            within: ending.within.clone(),
            directory_above: ending.directory_above.clone(),
        };
        vec![self.wait(id, Step::Clearing(ending), output)]
    }

    fn worktrees_removed(
        &mut self,
        id: RequestId,
        failed: Vec<RemoveWorktreeError>,
        left: Option<LeftBehind>,
    ) -> Vec<Output> {
        let mut ending = match self.take_step(id) {
            Some(Step::Clearing(ending)) => ending,
            Some(Step::RemovingCheckout(removing)) if removing.what == WhatToRemove::Worktree => {
                let removed = failed.into_iter().next().map_or(Ok(None), Err);
                return self.checkout_removed(id, removing, removed);
            }
            step => return self.not_now(id, step),
        };
        for path in &ending.worktrees {
            self.outdate(path);
        }
        let workspace = ending.workspace.parts().address.clone();
        let (mut not_found, mut without_git) = (Vec::new(), BTreeSet::new());
        for error in failed {
            let error = match error {
                RemoveWorktreeError::NothingFound { path, reason } => {
                    not_found.push(Unknown { path, reason });
                    continue;
                }
                RemoveWorktreeError::WithoutGit { path } => {
                    without_git.insert(path);
                    continue;
                }
                stays => stays,
            };
            if matches!(error, RemoveWorktreeError::GitAtWork { .. }) {
                self.tried_last(&workspace, LastTry::MetGit);
            }
            let stays = |path: &&PathBuf| *path != error.path();
            let error = EndWorkspaceError::WorktreeLeft {
                workspace: workspace.clone(),
                left: ending.worktrees.iter().skip_while(stays).cloned().collect(),
                error: Box::new(error),
            };
            return vec![self.give_up(id, &workspace, error)];
        }
        if !ending.is_to_forget(&not_found, &without_git) {
            let error = EndWorkspaceError::ConsentNeeded {
                workspace: workspace.clone(),
                to_give_up: Box::new(ToGiveUp {
                    not_found,
                    without_git,
                    ..ToGiveUp::default()
                }),
                unfinished: None,
            };
            return vec![self.give_up(id, &workspace, error)];
        }
        ending.forget(not_found, without_git);
        ending.left = left;
        self.found.worktrees.retain(|worktree| {
            !ending.worktrees.contains(&worktree.path)
                && !ending.nothing_at.contains(&worktree.path)
                && !ending.files_at.contains(&worktree.path)
        });
        if !ending.worktrees.is_empty()
            && ending.nothing_at.is_empty()
            && let Some(project) = self.projects.get_mut(&workspace.project)
        {
            project.is_cleared = true;
        }
        ending.workspace.worktrees_removed(ending.how);
        match ending.how {
            End::Archive => {
                let workspace = ending.workspace.clone();
                let output = Output::Save { id, workspace };
                vec![self.wait(id, Step::Archiving(ending), output)]
            }
            End::Remove => {
                let workspace = ending.workspace.parts().address.clone();
                vec![self.wait(
                    id,
                    Step::Forgetting(ending),
                    Output::Forget { id, workspace },
                )]
            }
        }
    }

    fn forgotten(
        &mut self,
        id: RequestId,
        forgotten: Result<(), WorkspaceStoreError>,
    ) -> Vec<Output> {
        let ending = match self.take_step(id) {
            Some(Step::Forgetting(ending)) => ending,
            Some(Step::TakingBack {
                workspace,
                error,
                directory,
            }) => {
                return self.withdrawn(id, workspace, error, directory, forgotten);
            }
            Some(Step::Dropping(workspace)) => {
                return vec![self.record_dropped(id, workspace, forgotten)];
            }
            step => return self.not_now(id, step),
        };
        let workspace = &ending.workspace;
        if let Err(error) = forgotten {
            let error = EndWorkspaceError::NotKept {
                workspace: workspace.parts().address.clone(),
                error,
            };
            return vec![self.give_up(id, &workspace.parts().address, error)];
        }
        if let Some(Project {
            kept:
                Kept::Loaded {
                    workspaces,
                    retired,
                    ..
                },
            ..
        }) = self.projects.get_mut(&workspace.parts().address.project)
        {
            workspaces.remove(&workspace.parts().address);
            leave_children(workspaces, &workspace.parts().address);
            retired.insert(workspace.parts().address.clone());
        }
        vec![
            Output::Emit(WorkspacesEvent::WorkspaceRemoved {
                workspace: workspace.clone(),
                asked_by: self.who_asked(id),
            }),
            ended(id, ending),
        ]
    }

    /// An answer that the request `id` does not wait for changes nothing: it goes on waiting in `step`.
    fn not_now(&mut self, id: RequestId, step: Option<Step>) -> Vec<Output> {
        if let Some(step) = step {
            self.pending = Some(Pending { id, step });
        }
        Vec::new()
    }

    /// Holds `workspace` as it was kept.
    fn keep(&mut self, workspace: &Workspace) {
        if let Some(Project {
            kept:
                Kept::Loaded {
                    workspaces,
                    retired,
                    forgotten,
                    ..
                },
            ..
        }) = self.projects.get_mut(&workspace.parts().address.project)
        {
            retired.remove(&workspace.parts().address);
            forgotten.remove(&workspace.parts().address);
            workspaces.insert(workspace.parts().address.clone(), workspace.clone());
        }
    }

    /// What ending the workspace at `address` takes, when it can end.
    fn ending(
        &self,
        address: &WorkspaceAddress,
        how: End,
        consent: Consent,
    ) -> Result<Ending, EndWorkspaceError> {
        let unknown = || EndWorkspaceError::NoWorkspace {
            workspace: address.clone(),
        };
        let project = self.projects.get(&address.project).ok_or_else(unknown)?;
        // Before the search, what is at the places of its worktrees may be somebody else's.
        // In a directory that is empty now nothing is, and what was there is proven or not where it is removed.
        let is_emptied = project.searched == Searched::Emptied;
        let workspaces = match (project.contents(), project.loaded()) {
            (Ok((workspaces, _)), _) => workspaces,
            (Err(_), Some(workspaces)) if is_emptied => workspaces,
            (Err(not_ready), _) => return Err(not_ready_to_end(&address.project, not_ready)),
        };
        if let Some(unreadable) = project.unreadable().and_then(|all| all.get(address)) {
            return Err(EndWorkspaceError::Unreadable {
                workspace: address.clone(),
                reason: unreadable.reason.clone(),
            });
        }
        let workspace = workspaces.get(address).ok_or_else(unknown)?;
        if workspace.parts().machine != self.this_machine {
            return Err(EndWorkspaceError::OnOtherMachine {
                workspace: address.clone(),
                machine: workspace.parts().machine.clone(),
            });
        }
        let directory =
            project
                .stated
                .directory
                .as_deref()
                .ok_or_else(|| EndWorkspaceError::NoDirectory {
                    project: address.project.clone(),
                })?;
        let Premises {
            directory: own,
            worktrees,
            of_others,
        } = self.premises(workspace, directory);
        let clone = self.found.worktrees.iter().find(|worktree| {
            worktree.kind == WorktreeKind::Clone && worktrees.contains(&worktree.path)
        });
        if let Some(clone) = clone.filter(|_| !is_emptied) {
            return Err(EndWorkspaceError::IsClone {
                workspace: address.clone(),
                path: clone.path.clone(),
            });
        }
        let above = workspace.parts().directory.below(directory);
        Ok(Ending {
            workspace: workspace.clone(),
            how,
            worktrees,
            within: directory.into(),
            // Also when it was archived: nothing else gets its name, and what stayed then may be gone.
            directory_above: workspace.has_directory_above().then_some(above),
            directory: own,
            of_others,
            consent,
            caller: None,
            tried: Tried::AsAsked,
            not_loaded: Vec::new(),
            declared: Declared::new(),
            nothing_at: BTreeSet::new(),
            files_at: BTreeSet::new(),
            losing_clone: BTreeSet::new(),
            merged: BTreeMap::new(),
            left: None,
        })
    }

    /// Where `workspace` is below the directory `of_project`, and what is its own there.
    fn premises(&self, workspace: &Workspace, of_project: &Path) -> Premises {
        if !workspace.may_have_worktrees() {
            return Premises::default();
        }
        let directory = workspace.parts().directory.below(of_project);
        let (mut of_others, worktrees): (Vec<_>, Vec<_>) = workspace
            .worktrees(of_project)
            .into_iter()
            .partition(|path| self.is_in_the_way(workspace, path));
        let is_checkout = self.found.worktrees.iter().any(|it| it.path == directory);
        if workspace.has_directory_above() && is_checkout {
            of_others.push(directory.clone());
        }
        Premises {
            directory: (!of_others.contains(&directory)).then_some(directory),
            worktrees,
            of_others,
        }
    }

    /// Whether the checkout at `path`, where `workspace` has a worktree, is somebody else's: one of a repository that
    /// the workspace does not touch, or a clone where a worktree was still to be made or to go: a workspace that is a
    /// clone itself never begins either.
    fn is_in_the_way(&self, workspace: &Workspace, path: &Path) -> bool {
        let Some(found) = self.found.worktrees.iter().find(|it| it.path == path) else {
            return false;
        };
        let touched = &workspace.parts().repositories;
        let is_of_another = !touched.is_empty()
            && !touched
                .iter()
                .any(|touched| found.repository() == Some(&touched.repository));
        is_of_another
            || (found.kind == WorktreeKind::Clone && workspace.parts().unfinished.is_some())
    }

    /// The workspace that the worktree at `path` becomes `now`, called `name` when one is set.
    fn adopt(
        &self,
        path: &Path,
        name: Option<WorkspaceName>,
        now: DateTime<Utc>,
    ) -> Result<Workspace, AdoptError> {
        let (project_name, project, directory) = self
            .project_at(path)
            .ok_or_else(|| AdoptError::NoProject { path: path.into() })?;
        let (workspaces, retired) = project.contents().map_err(|not_ready| match not_ready {
            NotReady::Reading => AdoptError::NotLoaded {
                project: project_name.clone(),
            },
            NotReady::Unavailable { error } => AdoptError::Unavailable {
                project: project_name.clone(),
                error,
            },
        })?;
        let worktree = self
            .found
            .worktrees
            .iter()
            .find(|worktree| worktree.path == path && worktree.kind != WorktreeKind::HalfMade)
            .ok_or_else(|| self.not_found(path))?;
        if let Some(workspace) = self.owner_at(path) {
            return Err(AdoptError::Adopted {
                path: path.into(),
                workspace: workspace.clone(),
            });
        }
        let before = project.workspace_before(path);
        let address = match (before, name) {
            (Some((before, _)), None) => before.clone(),
            (_, name) => address(project_name, path, &directory, name)?,
        };
        let again = before.filter(|(before, _)| **before == address);
        let is_retired = retired.contains(&address) && again.is_none();
        if workspaces.contains_key(&address) || is_retired {
            return Err(AdoptError::NameTaken { workspace: address });
        }
        let repository = worktree.repository().map(|it| WorkspaceRepository {
            repository: it.clone(),
            branches: worktree.branch.iter().cloned().collect(),
            base: None,
        });
        if let Some(wanted) = &repository {
            for branch in &wanted.branches {
                if let Some(owner) = owner_of(workspaces, &wanted.repository, branch) {
                    return Err(AdoptError::BranchTaken {
                        branch: branch.clone(),
                        workspace: owner.parts().address.clone(),
                    });
                }
            }
        }
        Ok(Workspace::adopted(ToAdopt {
            address,
            placed_at: again.map_or(Some(now), |(_, clone)| clone.placed_at),
            machine: self.this_machine.clone(),
            directory,
            repository,
        }))
    }

    /// Why no worktree is known at `path`: there is none, or it could not be read.
    fn not_found(&self, path: &Path) -> AdoptError {
        match self.unread_at(path) {
            Some((path, reason)) => AdoptError::NotRead {
                path: path.into(),
                reason: reason.into(),
            },
            None => AdoptError::NoWorktree { path: path.into() },
        }
    }

    /// The place at `path`, or around it, that could not be read, and why.
    fn unread_at(&self, path: &Path) -> Option<(&Path, &str)> {
        let broken = self.found.broken.get_key_value(path);
        broken
            .map(|(path, reason)| (path.as_path(), reason.as_str()))
            .or_else(|| self.found.unreadable_at(path))
    }

    /// The project with the deepest directory around `path`, and where `path` is below it.
    fn project_at(&self, path: &Path) -> Option<(&ProjectName, &Project, WorkspaceDir)> {
        self.projects
            .iter()
            .filter_map(|(name, project)| {
                let directory = project.stated.directory.as_deref()?;
                let below = WorkspaceDir::new(path.strip_prefix(directory).ok()?).ok()?;
                Some((name, project, below))
            })
            .min_by_key(|(_, _, below)| below.as_path().components().count())
    }

    /// Whether the project around `path` says which worktrees are in it.
    fn is_listed_in(&self, path: &Path) -> bool {
        self.project_at(path).is_some_and(|(_, project, _)| {
            project.searched != Searched::NotYet && project.loaded().is_some()
        })
    }

    /// The name of the workspace that has the worktree at `path`, also when its record cannot be read: what is in the
    /// directory of such a one, or directly in that, is its own.
    fn owner_at(&self, path: &Path) -> Option<&WorkspaceAddress> {
        let mut places = self.places();
        places
            .find(|place| place.has(&place.path, path))
            .map(|place| place.workspace)
    }

    /// Where the workspaces are on this machine: every worktree of each that is not archived, and the directory of each
    /// whose record cannot be read. Of a project that was not loaded, none is known.
    fn places(&self) -> impl Iterator<Item = Place<'_>> {
        let of_projects = || {
            self.projects
                .values()
                .filter_map(|project| Some((project, project.stated.directory.as_deref()?)))
        };
        let worktrees = of_projects()
            .flat_map(|(project, directory)| {
                let workspaces = project.loaded().into_iter().flat_map(BTreeMap::values);
                workspaces.map(move |workspace| (workspace, directory))
            })
            .filter(|(workspace, _)| {
                workspace.parts().machine == self.this_machine && workspace.may_have_worktrees()
            })
            .flat_map(|(workspace, directory)| {
                let worktrees = workspace.worktrees(directory).into_iter();
                worktrees.map(|path| Place {
                    workspace: &workspace.parts().address,
                    path,
                    holds: Holds::Itself,
                })
            });
        let unreadable = of_projects().flat_map(|(project, of_project)| {
            let unreadable = project.unreadable().into_iter().flatten();
            unreadable.map(move |(workspace, it)| {
                let path = it.directory.below(of_project);
                let holds = if path == of_project {
                    Holds::Itself
                } else {
                    Holds::WhatIsInIt
                };
                Place {
                    workspace,
                    path,
                    holds,
                }
            })
        });
        worktrees.chain(unreadable)
    }
}

/// A directory of this machine that is a workspace's.
struct Place<'a> {
    workspace: &'a WorkspaceAddress,
    path: PathBuf,
    holds: Holds,
}

/// What is the workspace's at its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    /// The worktree there.
    Itself,
    /// That, or each worktree directly in it.
    WhatIsInIt,
}

impl Place<'_> {
    /// Whether the worktree at `path` is the workspace's, when this place is at `at`.
    fn has(&self, at: &Path, path: &Path) -> bool {
        self.holds.reaches(at, path)
    }
}

impl Holds {
    /// Whether the worktree at `path` is the workspace's whose place is at `at`.
    fn reaches(self, at: &Path, path: &Path) -> bool {
        path == at || (self == Self::WhatIsInIt && path.parent() == Some(at))
    }
}

/// Where `path` really is, for the end of `workspace`.
fn really_at<'a>(
    workspace: &WorkspaceAddress,
    path: &Path,
    resolved: &'a BTreeMap<PathBuf, PathBuf>,
) -> Result<&'a PathBuf, EndWorkspaceError> {
    resolved.get(path).ok_or_else(|| {
        let path = path.to_path_buf();
        let reason = format!("where `{}` really is, is not known", path.display());
        let error = Box::new(RemoveWorktreeError::NotRemoved { path, reason });
        EndWorkspaceError::WorktreeLeft {
            workspace: workspace.clone(),
            error,
            left: Vec::new(),
        }
    })
}

/// The first project in or around a worktree of `ending` whose workspaces were not known when it was looked at what is
/// in there: nobody could name a folder of theirs. One that was loaded since is one too.
fn near_not_loaded<'a>(
    ending: &'a Ending,
    resolved: &BTreeMap<PathBuf, PathBuf>,
) -> Result<Option<&'a NotLoaded>, EndWorkspaceError> {
    let real = |path| really_at(&ending.workspace.parts().address, path, resolved);
    for it in &ending.not_loaded {
        let directory = real(&it.directory)?;
        for worktree in &ending.worktrees {
            let worktree = real(worktree)?;
            if worktree.starts_with(directory) || directory.starts_with(worktree) {
                return Ok(Some(it));
            }
        }
    }
    Ok(None)
}

fn not_ready_to_end(project: &ProjectName, not_ready: NotReady) -> EndWorkspaceError {
    let project = project.clone();
    match not_ready {
        NotReady::Reading => EndWorkspaceError::NotLoaded { project },
        NotReady::Unavailable { error } => EndWorkspaceError::Unavailable { project, error },
    }
}

impl Ending {
    /// What may end with the workspace.
    fn may_end(&self) -> MayEnd {
        match self.tried {
            Tried::AsAsked | Tried::Again => MayEnd::UnlessItWorks {
                agreed: self.consent.end_sessions.clone(),
            },
            Tried::AfterGit => MayEnd::NothingNew,
        }
    }

    /// Where what runs in the workspace is looked for, and ended.
    fn premises(&self) -> Premises {
        Premises {
            directory: self.directory.clone(),
            worktrees: self.worktrees.clone(),
            of_others: self.of_others.clone(),
        }
    }

    /// Whether each worktree that was `not_found`, or is `without_git`, may be forgotten.
    fn is_to_forget(&self, not_found: &[Unknown], without_git: &BTreeSet<PathBuf>) -> bool {
        let not_found = not_found.iter().map(|it| &it.path);
        not_found
            .chain(without_git)
            .all(|path| self.consent.forget.contains(path))
    }

    /// Goes on without the worktrees that were `not_found`, and without those that are `without_git`.
    fn forget(&mut self, not_found: Vec<Unknown>, without_git: BTreeSet<PathBuf>) {
        self.nothing_at
            .extend(not_found.into_iter().map(|it| it.path));
        self.files_at.extend(without_git);
        let is_forgotten =
            |path: &PathBuf| self.nothing_at.contains(path) || self.files_at.contains(path);
        self.worktrees.retain(|path| !is_forgotten(path));
        self.merged.retain(|path, _| !is_forgotten(path));
    }

    /// Its worktrees, each with what was agreed to for it.
    fn to_remove(&self) -> Vec<WorktreeToRemove> {
        let mut worktrees = Vec::new();
        for path in &self.worktrees {
            worktrees.push(WorktreeToRemove {
                path: path.clone(),
                if_work_is_lost: if self.consent.lose_work.contains(path) {
                    IfWorkIsLost::LoseIt
                } else {
                    IfWorkIsLost::Refuse
                },
                named: self
                    .consent
                    .lose_work
                    .iter()
                    .filter(|named| *named != path && named.starts_with(path))
                    .chain(&self.losing_clone)
                    .cloned()
                    .collect(),
                merged_at: self.merged.get(path).map(|merge| merge.commit.clone()),
            });
        }
        worktrees
    }

    /// What is kept of the consent, for when this is cut off: the work may be lost only when that goes for every
    /// worktree, because what is kept names none. One that is forgotten now may be there again then, and what is nested
    /// in one has to be named again.
    fn if_work_is_lost(&self) -> IfWorkIsLost {
        let is_for_each = self
            .worktrees
            .iter()
            .all(|path| self.consent.lose_work.contains(path));
        let none_is_forgotten = self.nothing_at.is_empty() && self.files_at.is_empty();
        if is_for_each && none_is_forgotten && !self.worktrees.is_empty() {
            IfWorkIsLost::LoseIt
        } else {
            IfWorkIsLost::Refuse
        }
    }
}

impl Project {
    /// The workspace that the clone at `path` was until it was forgotten, and may be again.
    fn workspace_before(&self, path: &Path) -> Option<(&WorkspaceAddress, &ForgottenClone)> {
        let Kept::Loaded { forgotten, .. } = &self.kept else {
            return None;
        };
        let mut forgotten = forgotten.iter();
        forgotten.find(|(_, clone)| clone.directory == path)
    }

    /// Its workspaces, and the addresses that are not used again, once both what was kept and what is in its directory
    /// are known.
    fn contents(
        &self,
    ) -> Result<
        (
            &BTreeMap<WorkspaceAddress, Workspace>,
            &BTreeSet<WorkspaceAddress>,
        ),
        NotReady,
    > {
        let (workspaces, retired) = match &self.kept {
            Kept::Loading => return Err(NotReady::Reading),
            Kept::Unavailable { error } => {
                return Err(NotReady::Unavailable {
                    error: ProjectUnavailable::NotKept {
                        error: error.clone(),
                    },
                });
            }
            Kept::Loaded {
                workspaces,
                retired,
                ..
            } => (workspaces, retired),
        };
        match &self.searched {
            Searched::Whole => Ok((workspaces, retired)),
            Searched::NotYet | Searched::Empty => Err(NotReady::Reading),
            Searched::Emptied => Err(NotReady::Unavailable {
                error: ProjectUnavailable::Emptied {
                    path: self.stated.directory.clone().unwrap_or_default(),
                },
            }),
            Searched::Unreadable { path, reason } => Err(NotReady::Unavailable {
                error: ProjectUnavailable::NotSearched {
                    path: path.clone(),
                    reason: reason.clone(),
                },
            }),
        }
    }

    /// Whether its directory is `directory`, or below it.
    fn is_in(&self, directory: &Path) -> bool {
        let own = self.stated.directory.as_deref();
        own.is_some_and(|own| own.starts_with(directory))
    }

    /// Each repository that was named for it or for its default set.
    fn named(&self) -> impl Iterator<Item = &NamedRepository> {
        let stated = &self.stated;
        stated
            .repositories
            .iter()
            .chain(&stated.default_repositories)
    }

    /// Its workspaces whose records cannot be read, once it is known which these are.
    fn unreadable(&self) -> Option<&BTreeMap<WorkspaceAddress, Unreadable>> {
        match &self.kept {
            Kept::Loaded { unreadable, .. } => Some(unreadable),
            Kept::Loading | Kept::Unavailable { .. } => None,
        }
    }

    /// Its workspaces, once they were read.
    fn loaded(&self) -> Option<&BTreeMap<WorkspaceAddress, Workspace>> {
        match &self.kept {
            Kept::Loaded { workspaces, .. } => Some(workspaces),
            Kept::Loading | Kept::Unavailable { .. } => None,
        }
    }
}

/// The one of `workspaces` that [holds](Workspace::holds) `branch` of `repository`.
fn owner_of<'a>(
    workspaces: &'a BTreeMap<WorkspaceAddress, Workspace>,
    repository: &Repository,
    branch: &BranchName,
) -> Option<&'a Workspace> {
    workspaces
        .values()
        .find(|workspace| workspace.holds(repository, branch))
}

/// The children of the workspace at `removed` have no parent any more.
fn leave_children(
    workspaces: &mut BTreeMap<WorkspaceAddress, Workspace>,
    removed: &WorkspaceAddress,
) {
    for workspace in workspaces.values_mut() {
        if workspace.parts().parent.as_ref() == Some(removed) {
            workspace.parent_removed();
        }
    }
}

fn not_started(id: RequestId, error: StartWorkspaceError) -> Output {
    Output::Answer {
        id,
        answer: Answer::Started(Err(error)),
    }
}

/// Whether what is `at` the path of a worktree of `workspace` is that worktree on one of its branches, or nothing.
fn is_still_of(workspace: &Workspace, at: &WorkAt) -> bool {
    !at.is_there
        || workspace.parts().repositories.iter().any(|touched| {
            at.repository.as_ref() == Some(&touched.repository)
                && at
                    .branch
                    .as_ref()
                    .is_some_and(|branch| touched.branches.contains(branch))
        })
}

/// The answer that `workspace` was adopted.
fn adopted(id: RequestId, workspace: Workspace) -> Output {
    Output::Answer {
        id,
        answer: Answer::Adopted(Ok(workspace)),
    }
}

/// Of which worktrees among `known` it has to be asked whether their branch was merged, each with that branch: those
/// with commits on no remote that `consent` does not cover. Next to them, those that nobody can be asked about.
fn to_ask(
    known: &[WorkAt],
    consent: &Consent,
) -> (BTreeMap<PathBuf, BranchAt>, BTreeMap<PathBuf, MergedAt>) {
    let (mut branches, mut not_asked) = (BTreeMap::new(), BTreeMap::new());
    for at in known {
        let Some(head) = at.head.as_ref().filter(|head| head.unpushed > 0) else {
            continue;
        };
        if consent.lose_work.contains(&at.path) {
            continue;
        }
        let why_not = match (&at.repository, &at.branch) {
            (Some(repository), Some(branch)) => {
                let branch = BranchAt {
                    repository: repository.clone(),
                    branch: branch.clone(),
                    commit: head.commit.clone(),
                };
                branches.insert(at.path.clone(), branch);
                continue;
            }
            (None, _) => MergedAt::NotAnswered {
                reason: "its clone has no `origin` that names a repository".into(),
            },
            (Some(_), None) => MergedAt::NotAnswered {
                reason: "no branch is checked out".into(),
            },
        };
        not_asked.insert(at.path.clone(), why_not);
    }
    (branches, not_asked)
}

/// Takes the commits that were `merged` out of the work of each worktree among `known`, and returns those merges.
fn take_out_merged(
    known: &mut [WorkAt],
    merged: &BTreeMap<PathBuf, MergedAt>,
) -> BTreeMap<PathBuf, Merge> {
    let mut merges = BTreeMap::new();
    for at in known {
        if let (Some(MergedAt::Merged { pull_request }), Some(head)) =
            (merged.get(&at.path), &at.head)
        {
            at.work = at.work.without_commits_of(head);
            let merge = Merge {
                commit: head.commit.clone(),
                pull_request: *pull_request,
            };
            merges.insert(at.path.clone(), merge);
        }
    }
    merges
}

/// The answer that the workspace of `ending` ended.
fn ended(id: RequestId, ending: Ending) -> Output {
    let workspace = ending.workspace;
    Output::Answer {
        id,
        answer: if ending.nothing_at.is_empty()
            && ending.files_at.is_empty()
            && ending.merged.is_empty()
            && ending.left.is_none()
        {
            Answer::Ended(Ok(workspace))
        } else {
            let merged = ending.merged.into_iter();
            Answer::EndedNoting {
                workspace,
                nothing_at: ending.nothing_at,
                files_at: ending.files_at,
                merged: merged
                    .map(|(path, merge)| (path, merge.pull_request))
                    .collect(),
                left: ending.left,
            }
        },
    }
}

fn not_ended(id: RequestId, error: EndWorkspaceError) -> Output {
    Output::Answer {
        id,
        answer: Answer::Ended(Err(error)),
    }
}

fn not_removed(id: RequestId, error: RemoveCheckoutError) -> Output {
    Output::Answer {
        id,
        answer: Answer::Removed(Err(error)),
    }
}

/// The address of a workspace of `project` at `path`, which is `directory` below the project's: its folders from
/// the directories in between, and `name`, or the one its own directory gives.
fn address(
    project: &ProjectName,
    path: &Path,
    directory: &WorkspaceDir,
    name: Option<WorkspaceName>,
) -> Result<WorkspaceAddress, AdoptError> {
    let folders = discovered::folders_of(directory.as_path())
        .map_err(|directory| AdoptError::NoFolderName { directory })?;
    let name = name
        .or_else(|| discovered::proposed_name(&path.file_name()?.to_string_lossy()))
        .ok_or_else(|| AdoptError::NoName { path: path.into() })?;
    Ok(WorkspaceAddress {
        project: project.clone(),
        folders,
        name,
    })
}
