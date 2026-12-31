//! The edge of the workspaces inside a daemon.
//!
//! One task owns the state machine of the workspaces, `komrade_workspaces::Workspaces`: it hands it one input at a
//! time and carries out what it returns. What an output asks for, of the store or of git, runs on a task of its own,
//! and its end is the next input. So a clone that takes minutes holds up no other request, and nothing holds up a
//! snapshot.
//!
//! It starts with the projects that this daemon is the hub of, and is told all of them again when one is another one
//! ([`WorkspacesServer::state_projects`]).
//! It searches their directories when the state machine says so, and tells it every few minutes that a search is due.
//! The worktrees of a workspace go once its [`Occupants`] say that nothing komrade runs there does any more.
//! Before it refuses to lose commits that are on no remote, it asks its [`Merges`] whether their branch was merged.
//! What a number is that I start a workspace from, it asks its [`ForgeItems`].
//! What was cut off before the daemon started is finished after the first, once for each workspace, and how that went
//! is logged.
//!
//! It measures the [build directories](BuildDirectories) of the worktrees in a project while a client follows them,
//! one worktree after another, and cleans those of one when a client asks: neither holds up a request.
//!
//! It reads which files git tracks in a worktree while a client follows them, and again each time its index was written.
//!
//! It keeps how the panes of each workspace are laid out next to that, with a state machine of its own: a change of one is
//! told to every client and answered at once, and saved after that.
//!
//! Each time the tree is another one, it publishes what is, each part under the next revision, before the request that
//! made it so is answered.
//!
//! | Type | Is |
//! |---|---|
//! | [`WorkspacesContext`] | The parts the workspaces are handed: their stores, the worktrees of this machine, how branches are named, and how often it is searched. |
//! | [`WorkspacesServer`] | The handle of the task: what the control server mounts. |
//! | [`WorktreeFilesServer`] | The files of each worktree, as a subject: mounted next to it. |
//! | [`LayoutsServer`] | How the panes of every workspace are laid out, as a subject: mounted next to it too. |
//! | [`WorkspacesEvents`] | What the workspaces tell without being asked, for the daemon to put on its bus. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it runs a task and its channels on Tokio.
//! The mapping to the wire, and which failures of a search are new, and what is measured and read next, and how panes
//! are laid out, are sans-IO code.

mod files;
mod layouts;
mod sizes;
mod unread;
mod wire;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::Utc;
use kibernetika_controller_runtime::{Controller, Nudge, run};
use komrade_control_api::{Actor, Revision, RunId, Snapshot};
use komrade_control_server::{
    FeatureServer, MayFollow, Publisher, Reply, SnapshotError, SnapshotResult, SubjectPublisher,
    SubjectServer, SubjectSnapshotError, SubjectSnapshotResult,
};
use komrade_kernel::{
    AskedBy, BranchName, ItemNumber, MachineName, ProjectName, Repository, SessionId,
    WorkspaceAddress,
};
use komrade_workspaces::{
    Answer, AskForge, BranchAt, BranchNaming, BuildDirectoriesError, Checkouts, Claimed, Cleaned,
    EndOccupantsError, EnrollError, FetchBranchError, ForgeItems, HubProject, IfOneFails, Input,
    LayoutStore, LayoutStoreError, LeftBehind, LeftInError, LookedUp, MadeWorktree, MergedAt,
    Merges, Occupant, Occupants, Occupied, Output, OutsideProjects, PaneLayout, ReadOccupantsError,
    ReadWorktreeError, RemoveWorktreeError, Request, RequestId, TakeBackError, VacateError, WorkAt,
    WorkspaceStore, WorkspaceStores, Workspaces, WorkspacesEvent, WorktreeIndex, WorktreeToMake,
    WorktreeToRemove, WorktreesNotMade,
};
use komrade_workspaces_api::{
    AddRepository, AdoptWorktree, BuildDirectories, BuildDirectoriesIn, BuildDirectory, BuildSizes,
    CleanBuildDirectories, CleanBuildDirectoriesError, Ended, EveryWorkspace, FileList, FilesIn,
    ForgetWorkspace, Forgotten, LayoutList, ListBranches, PlaceTab, ProposeWorkspace,
    RemoveWorkspace, RemoveWorktree, RenameWorkspace, StartWorkspace, StartWorkspaceError, Tree,
    TreeChange, Workspace, WorkspaceLayouts, WorkspacesOperation, WorktreeFiles,
};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;

use crate::files::{Files, Found, ReadingId};
use crate::layouts::{ChangeLayout, LayoutStep, ServedLayouts};
use crate::sizes::{Followed, Published, Sizes, every_worktree_in};
use crate::unread::Unread;
use crate::wire::Asked;

/// The parts the workspaces of a daemon are handed.
pub trait WorkspacesContext: Send + Sync + 'static {
    /// The stores of the workspaces: the archive of the daemon, of which they see their own.
    type Stores: WorkspaceStores + 'static;

    /// The worktrees of this machine.
    type Checkouts: Checkouts + 'static;

    fn stores(&self) -> &Self::Stores;

    fn checkouts(&self) -> &Self::Checkouts;

    /// How the branch of a new workspace is named after its prompt.
    fn branch_naming(&self) -> BranchNaming;

    /// How long after the worktrees in no project were looked for they are looked for again, while somebody follows the
    /// tree. It leaves with `[projects]`.
    fn search_outside_every(&self) -> Duration {
        SEARCH_OUTSIDE_EVERY
    }

    /// How long after a search the next is due, which finds the worktrees that I made and removed by hand.
    fn search_every(&self) -> Duration {
        SEARCH_EVERY
    }

    /// How long what runs in a workspace may take to join it or to end, before that is given up.
    fn occupants_within(&self) -> Duration {
        OCCUPANTS_WITHIN
    }

    /// How long it may take to say whether a branch was merged, before that is not known. All of a workspace are asked
    /// side by side.
    fn merges_within(&self) -> Duration {
        MERGES_WITHIN
    }

    /// How long the forges may take to say what has a number, before that is not known.
    fn look_up_within(&self) -> Duration {
        LOOK_UP_WITHIN
    }
}

/// A search of twenty checkouts takes milliseconds, and one of a hundred and fifty a second.
const SEARCH_EVERY: Duration = Duration::from_mins(5);

/// Whoever looks at the tree sees a worktree that was made by hand in no project this soon.
const SEARCH_OUTSIDE_EVERY: Duration = Duration::from_secs(10);

/// A terminal ends in milliseconds. One request is carried out at a time, so a tmux that hangs would hold up them all.
const OCCUPANTS_WITHIN: Duration = Duration::from_secs(30);

/// A forge answers within a second, and I wait for it.
const MERGES_WITHIN: Duration = Duration::from_secs(5);

/// Whoever fills the contract gives each forge five seconds, and says of it why it did not answer.
const LOOK_UP_WITHIN: Duration = Duration::from_secs(8);

/// The workspaces inside a daemon: the handle of the task that owns them. A clone reaches the same task.
#[derive(Clone)]
pub struct WorkspacesServer {
    messages: mpsc::UnboundedSender<Message>,
    publisher: Arc<Publisher<TreeChange>>,
    sizes: Arc<SubjectPublisher<BuildDirectories>>,
    files: Arc<SubjectPublisher<WorktreeFiles>>,
    layouts: Arc<SubjectPublisher<WorkspaceLayouts>>,
    followed: Arc<FollowedTree>,
}

/// The files of each worktree of the tree, read while somebody follows them. A clone reaches the same task.
#[derive(Clone)]
pub struct WorktreeFilesServer {
    messages: mpsc::UnboundedSender<Message>,
    publisher: Arc<SubjectPublisher<WorktreeFiles>>,
}

/// How the panes of every workspace are laid out. A clone reaches the same task.
#[derive(Clone)]
pub struct LayoutsServer {
    messages: mpsc::UnboundedSender<Message>,
    publisher: Arc<SubjectPublisher<WorkspaceLayouts>>,
}

/// Whether somebody follows the tree, or what is made of it. The worktrees in no project are looked for only then, and
/// more often for the tree itself.
#[derive(Default)]
struct FollowedTree {
    is_followed: AtomicBool,
    /// Whether somebody follows the rows that another feature makes of it.
    is_followed_elsewhere: AtomicBool,
}

impl FollowedTree {
    fn is_looked_at(&self) -> bool {
        self.is_followed.load(Ordering::SeqCst) || self.is_followed_elsewhere.load(Ordering::SeqCst)
    }
}

/// What the workspaces tell without being asked, in the order in which it happened.
///
/// The daemon takes every event and puts it on its bus; events that nobody takes wait here.
pub struct WorkspacesEvents {
    events: mpsc::UnboundedReceiver<WorkspacesEvent>,
}

impl WorkspacesEvents {
    /// The next event. Waits until there is one, and is `None` once the workspaces are gone.
    pub async fn next(&mut self) -> Option<WorkspacesEvent> {
        self.events.recv().await
    }
}

/// The projects of the fleet, as its directory says them at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatedProjects {
    /// Those whose hub this daemon is.
    pub projects: Vec<HubProject>,
    /// The hub of each of the others: whoever wants to start something in one is told so.
    pub elsewhere: BTreeMap<ProjectName, MachineName>,
}

impl From<StatedProjects> for Input {
    fn from(stated: StatedProjects) -> Self {
        let StatedProjects {
            projects,
            elsewhere,
        } = stated;
        Self::ProjectsStated {
            projects,
            elsewhere,
        }
    }
}

/// What the task of the workspaces takes, one at a time.
enum Message {
    Operation(Actor, Box<WorkspacesOperation>, oneshot::Sender<Reply>),
    /// The daemon itself starts a workspace, for whoever asked it.
    Start(AskedBy, Box<StartWorkspace>, oneshot::Sender<Started>),
    Snapshot(oneshot::Sender<Snapshot<Tree>>),
    ProjectsStated(StatedProjects),
    ProjectRemoved(ProjectName),
    SearchDue,
    /// Somebody began to follow the tree.
    LookedAt,
    /// Somebody else says that a search is due, also when one runs. Nothing is measured for it.
    SearchNow,
    /// The same of the worktrees in no project alone.
    SearchOutsideDue,
    SearchOutsideNow,
    /// Whether anybody follows the build directories of a project.
    SizesFollowed(Option<ProjectName>, Followed),
    Sizes(
        Option<ProjectName>,
        oneshot::Sender<Option<Snapshot<BuildSizes>>>,
    ),
    /// Whether anybody follows the files of the worktree at a path.
    FilesFollowed(PathBuf, Followed),
    Files(PathBuf, oneshot::Sender<Option<Snapshot<Arc<FileList>>>>),
    /// What a reading of the worktree at a path found.
    FilesFound(PathBuf, ReadingId, Found),
    LeftIn(
        ProjectName,
        oneshot::Sender<Result<BTreeSet<WorkspaceAddress>, LeftInError>>,
    ),
    Claimed(oneshot::Sender<Claimed>),
    Layouts(LayoutWork),
}

/// How starting a workspace went.
type Started = Result<Workspace, StartWorkspaceError>;

/// Who waits for the answer to a request.
enum Waits {
    Client(oneshot::Sender<Reply>),
    /// The daemon itself, which asks for nothing else than to start a workspace.
    Host(oneshot::Sender<Started>),
}

/// What is asked of the layouts of the panes, or told to them.
enum LayoutWork {
    Change(ChangeLayout, oneshot::Sender<Reply>),
    Snapshot(oneshot::Sender<Snapshot<LayoutList>>),
    SessionEnded(SessionId),
    SessionsRecorded(BTreeSet<SessionId>),
    WorkspaceRemoved(WorkspaceAddress),
}

/// What a piece of work ends as.
enum Done {
    Input(Box<Input>),
    /// What the build directories of the worktree take, when that could be measured.
    Measured(PathBuf, Option<Vec<BuildDirectory>>),
    Cleaned(
        PathBuf,
        Result<Cleaned, BuildDirectoriesError>,
        oneshot::Sender<Reply>,
    ),
    /// The records of these workspaces were removed, and `input` says how that went.
    Removed {
        input: Box<Input>,
        gone: Vec<WorkspaceAddress>,
    },
    LayoutsRead(Result<Vec<PaneLayout>, LayoutStoreError>),
    /// The layout of a workspace was saved, or that failed and is logged.
    LayoutSaved(WorkspaceAddress),
}

/// Tells the task that a search is due, for as long as somebody holds the workspaces: of the projects, and of what is in
/// none while somebody looks.
struct Searches {
    messages: mpsc::WeakUnboundedSender<Message>,
    followed: Arc<FollowedTree>,
}

impl Controller for Searches {
    async fn reconcile_all(&self) {
        if let Some(messages) = self.messages.upgrade() {
            let _ = messages.send(Message::SearchDue);
            if self.followed.is_looked_at() {
                let _ = messages.send(Message::SearchOutsideDue);
            }
        }
    }
}

/// Tells the task that a search of the worktrees in no project is due, while somebody follows the tree.
struct SearchesOutside {
    messages: mpsc::WeakUnboundedSender<Message>,
    followed: Arc<FollowedTree>,
}

impl Controller for SearchesOutside {
    async fn reconcile_all(&self) {
        if self.followed.is_followed.load(Ordering::SeqCst)
            && let Some(messages) = self.messages.upgrade()
        {
            let _ = messages.send(Message::SearchOutsideDue);
        }
    }
}

impl WorkspacesServer {
    /// Starts the task that owns the workspaces over `context`, on the runtime that the caller runs on, for
    /// `this_machine`, the hub of `projects`: every one, because the first tree that is stated has these alone.
    ///
    /// The `occupants`, the `forges` and what is `outside` the projects are not in the context, because other features
    /// fill them.
    ///
    /// The snapshots of its live state name `run_id`, the run of the daemon.
    /// Its events come out of the [`WorkspacesEvents`] it returns.
    pub fn start<C: WorkspacesContext>(
        context: C,
        occupants: impl Occupants + 'static,
        forges: impl Merges + ForgeItems + 'static,
        outside: impl OutsideProjects + 'static,
        this_machine: MachineName,
        projects: StatedProjects,
        run_id: RunId,
    ) -> (Self, WorkspacesEvents) {
        let (messages, inbox) = mpsc::unbounded_channel();
        let (emitted, events) = mpsc::unbounded_channel();
        let publisher = Arc::new(Publisher::new());
        let sizes = Arc::new(SubjectPublisher::new());
        let files = Arc::new(SubjectPublisher::new());
        let layouts = Arc::new(SubjectPublisher::new());
        let followed = Arc::new(FollowedTree::default());
        let searches = Searches {
            messages: messages.downgrade(),
            followed: Arc::clone(&followed),
        };
        let mut background = JoinSet::new();
        background.spawn(run(searches, Nudge::new(), context.search_every()));
        let searches = SearchesOutside {
            messages: messages.downgrade(),
            followed: Arc::clone(&followed),
        };
        let every = context.search_outside_every();
        background.spawn(run(searches, Nudge::new(), every));
        let task = Task {
            workspaces: Workspaces::new(this_machine, context.branch_naming()).looking_outside(),
            context: Arc::new(context),
            occupants: Arc::new(occupants),
            forges: Arc::new(forges),
            outside: Arc::new(outside),
            work: JoinSet::new(),
            _background: background,
            unread: Unread::default(),
            replies: BTreeMap::new(),
            emitted,
            publisher: Arc::clone(&publisher),
            sizes: Sizes::default(),
            sizes_publisher: Arc::clone(&sizes),
            files: Files::default(),
            files_publisher: Arc::clone(&files),
            readings: BTreeMap::new(),
            layouts: None,
            is_reading_layouts: false,
            waiting_for_layouts: Vec::new(),
            layouts_publisher: Arc::clone(&layouts),
            messages: messages.downgrade(),
            run: run_id,
            published: Tree::default(),
            revision: Revision::INITIAL,
            next_request: 0,
        };
        tokio::spawn(task.run(projects, inbox));
        (
            Self {
                messages,
                publisher,
                sizes,
                files,
                layouts,
                followed,
            },
            WorkspacesEvents { events },
        )
    }

    /// Workspaces that are not running, because of what the daemon found as it started: every operation and every
    /// snapshot is told so.
    pub fn unavailable() -> Self {
        let (messages, _) = mpsc::unbounded_channel();
        let publisher = Arc::new(Publisher::new());
        publisher.close();
        let sizes = Arc::new(SubjectPublisher::new());
        sizes.close();
        let files = Arc::new(SubjectPublisher::new());
        files.close();
        let layouts = Arc::new(SubjectPublisher::new());
        layouts.close();
        Self {
            messages,
            publisher,
            sizes,
            files,
            layouts,
            followed: Arc::default(),
        }
    }

    /// The files of each worktree, to mount as a subject.
    pub fn files(&self) -> WorktreeFilesServer {
        WorktreeFilesServer {
            messages: self.messages.clone(),
            publisher: Arc::clone(&self.files),
        }
    }

    /// How the panes of every workspace are laid out, to mount as a subject.
    pub fn layouts(&self) -> LayoutsServer {
        LayoutsServer {
            messages: self.messages.clone(),
            publisher: Arc::clone(&self.layouts),
        }
    }

    /// komrade let go of the session `id`: its tab goes. It is not told of one whose terminal is only down, because
    /// opening that goes on with it.
    pub fn session_ended(&self, id: SessionId) {
        let ended = LayoutWork::SessionEnded(id);
        let _ = self.messages.send(Message::Layouts(ended));
    }

    /// `recorded` are all the sessions that komrade keeps a record of, as the daemon starts: a tab of any other goes,
    /// because that session ended and nobody heard of it. It is said before anything is served, and not at all when one
    /// may be missing.
    pub fn sessions_recorded(&self, recorded: BTreeSet<SessionId>) {
        let recorded = LayoutWork::SessionsRecorded(recorded);
        let _ = self.messages.send(Message::Layouts(recorded));
    }

    /// The workspaces that are left in `project`, by its own name: see [`Workspaces::left_in`]. `None` when the
    /// workspaces do not run.
    pub async fn left_in(
        &self,
        project: &ProjectName,
    ) -> Option<Result<BTreeSet<WorkspaceAddress>, LeftInError>> {
        let (answer, answered) = oneshot::channel();
        let asked = Message::LeftIn(project.clone(), answer);
        self.messages.send(asked).ok()?;
        answered.await.ok()
    }

    /// What on this machine is a workspace's or a project's now: see [`Workspaces::claimed`]. `None` when the workspaces
    /// do not run.
    pub async fn claimed(&self) -> Option<Claimed> {
        let (answer, answered) = oneshot::channel();
        self.messages.send(Message::Claimed(answer)).ok()?;
        answered.await.ok()
    }

    /// Starts a workspace for the host itself, as `asked_by` whoever asked it to, and answers what a client gets that asks
    /// for one. `None` when the workspaces do not run, also when they broke off halfway: part of it may be there then.
    ///
    /// The workspace is made to the end, also when this is dropped.
    pub async fn start_workspace(
        &self,
        asked_by: AskedBy,
        start: StartWorkspace,
    ) -> Option<Result<Workspace, StartWorkspaceError>> {
        let (answer, answered) = oneshot::channel();
        let message = Message::Start(asked_by, Box::new(start), answer);
        self.messages.send(message).ok()?;
        answered.await.ok()
    }

    /// This daemon is the hub of `projects` now, and of no other. The worktrees of one that is not among them, and
    /// what was kept of it, stay as they are.
    pub fn state_projects(&self, projects: StatedProjects) {
        // The task is gone when it failed, which it logged, and every operation says so.
        let _ = self.messages.send(Message::ProjectsStated(projects));
    }

    /// Searches the projects now, and not when the next search is due: a worktree may have come or gone. A search that
    /// runs may have passed it, and is done again.
    pub fn search_now(&self) {
        let _ = self.messages.send(Message::SearchNow);
    }

    /// Looks for the worktrees in no project now, as [`search_now`](Self::search_now) does for the others, while somebody
    /// looks at them. Whoever begins to has them looked for anyway.
    pub fn search_outside_now(&self) {
        if self.followed.is_looked_at() {
            let _ = self.messages.send(Message::SearchOutsideNow);
        }
    }

    /// So many follow the rows that are made of the tree, who do not follow the tree itself. The worktrees in no project
    /// are looked for as the first of them begins.
    pub fn followed_elsewhere(&self, followers: usize) {
        let is_followed = &self.followed.is_followed_elsewhere;
        let was_followed = is_followed.swap(followers > 0, Ordering::SeqCst);
        if followers > 0 && !was_followed {
            let _ = self.messages.send(Message::SearchOutsideNow);
        }
    }
}

impl WorkspacesServer {
    /// `project` was removed from the fleet, after [`left_in`](Self::left_in) said that nothing is left in it. The
    /// clones that were workspaces of it are forgotten as those, and stay on their disk as they are.
    pub fn project_removed(&self, project: ProjectName) {
        let _ = self.messages.send(Message::ProjectRemoved(project));
    }
}

/// The build directories of each project, and of what is in none, measured while somebody follows them.
impl SubjectServer for WorkspacesServer {
    type Subject = BuildDirectories;

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self, name: &BuildDirectoriesIn) -> SubjectSnapshotResult<BuildSizes> {
        let (answer, answered) = oneshot::channel();
        let asked = Message::Sizes(name.project.clone(), answer);
        if self.messages.send(asked).is_err() {
            return Err(SubjectSnapshotError::Unavailable.into());
        }
        match answered.await {
            Ok(Some(snapshot)) => Ok(snapshot),
            Ok(None) => Err(SubjectSnapshotError::NotKnown.into()),
            Err(_) => Err(SubjectSnapshotError::Unavailable.into()),
        }
    }

    fn publisher(&self) -> &SubjectPublisher<BuildDirectories> {
        &self.sizes
    }

    fn followers_changed(&self, name: &BuildDirectoriesIn, followers: usize) {
        let followed = Message::SizesFollowed(name.project.clone(), Followed::by(followers));
        let _ = self.messages.send(followed);
    }
}

impl SubjectServer for WorktreeFilesServer {
    type Subject = WorktreeFiles;

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self, name: &FilesIn) -> SubjectSnapshotResult<FileList> {
        let (answer, answered) = oneshot::channel();
        let asked = Message::Files(name.path.clone(), answer);
        if self.messages.send(asked).is_err() {
            return Err(SubjectSnapshotError::Unavailable.into());
        }
        match answered.await {
            // It is copied here, and not on the task that every request waits for.
            Ok(Some(Snapshot {
                run,
                revision,
                state,
            })) => Ok(Snapshot {
                run,
                revision,
                state: Arc::unwrap_or_clone(state),
            }),
            Ok(None) => Err(SubjectSnapshotError::NotKnown.into()),
            Err(_) => Err(SubjectSnapshotError::Unavailable.into()),
        }
    }

    fn publisher(&self) -> &SubjectPublisher<WorktreeFiles> {
        &self.publisher
    }

    fn followers_changed(&self, name: &FilesIn, followers: usize) {
        let followed = Message::FilesFollowed(name.path.clone(), Followed::by(followers));
        let _ = self.messages.send(followed);
    }
}

impl SubjectServer for LayoutsServer {
    type Subject = WorkspaceLayouts;

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    /// Answered once what was kept of them was read.
    async fn snapshot(&self, _: &EveryWorkspace) -> SubjectSnapshotResult<LayoutList> {
        let (answer, answered) = oneshot::channel();
        let asked = Message::Layouts(LayoutWork::Snapshot(answer));
        if self.messages.send(asked).is_err() {
            return Err(SubjectSnapshotError::Unavailable.into());
        }
        answered
            .await
            .map_err(|_| SubjectSnapshotError::Unavailable.into())
    }

    fn publisher(&self) -> &SubjectPublisher<WorkspaceLayouts> {
        &self.publisher
    }

    /// They are kept whether anybody follows them or not.
    fn followers_changed(&self, _: &EveryWorkspace, _: usize) {}
}

impl FeatureServer for WorkspacesServer {
    type Feature = komrade_workspaces_api::Workspaces;

    async fn carry_out(&self, actor: Actor, operation: WorkspacesOperation) -> Reply {
        let (answer, answered) = oneshot::channel();
        if self
            .messages
            .send(Message::Operation(actor, Box::new(operation), answer))
            .is_err()
        {
            return Reply::unavailable();
        }
        answered.await.unwrap_or_else(|_| Reply::unavailable())
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> SnapshotResult<Tree> {
        let (answer, answered) = oneshot::channel();
        if self.messages.send(Message::Snapshot(answer)).is_err() {
            return Err(SnapshotError::Unavailable.into());
        }
        answered
            .await
            .map_err(|_| SnapshotError::Unavailable.into())
    }

    fn publisher(&self) -> &Publisher<TreeChange> {
        &self.publisher
    }

    fn followers_changed(&self, followers: usize) {
        let was_followed = self
            .followed
            .is_followed
            .swap(followers > 0, Ordering::SeqCst);
        if followers > 0 && !was_followed {
            // It is taken before the snapshot that this follower is given, which so says that it is searched again.
            let _ = self.messages.send(Message::LookedAt);
        }
    }
}

/// What the task holds.
struct Task<C, O, M, W> {
    context: Arc<C>,
    occupants: Arc<O>,
    forges: Arc<M>,
    outside: Arc<W>,
    workspaces: Workspaces,
    /// What outputs asked for, each of which ends as the input that answers it, and what is done to build directories.
    work: JoinSet<Box<Done>>,
    /// What tells when a search is due, which ends with this.
    _background: JoinSet<()>,
    /// What no search could read, which is in the log.
    unread: Unread,
    /// Who waits for the answer to each request.
    replies: BTreeMap<RequestId, Waits>,
    emitted: mpsc::UnboundedSender<WorkspacesEvent>,
    publisher: Arc<Publisher<TreeChange>>,
    /// What the build directories take, and what of it is to be measured.
    sizes: Sizes,
    sizes_publisher: Arc<SubjectPublisher<BuildDirectories>>,
    /// The files of the worktrees that somebody follows.
    files: Files,
    files_publisher: Arc<SubjectPublisher<WorktreeFiles>>,
    /// The task that reads each of those, which ends with this.
    readings: BTreeMap<PathBuf, JoinSet<()>>,
    /// None until they were read.
    layouts: Option<ServedLayouts>,
    /// Whether they are being read, the first time or again.
    is_reading_layouts: bool,
    /// What was asked and told meanwhile, in order.
    waiting_for_layouts: Vec<LayoutWork>,
    layouts_publisher: Arc<SubjectPublisher<WorkspaceLayouts>>,
    /// What those tasks tell this one, which holds no handle of itself.
    messages: mpsc::WeakUnboundedSender<Message>,
    run: RunId,
    /// The live state as it was last published.
    published: Tree,
    /// The revision of the last change published.
    revision: Revision,
    next_request: u64,
}

impl<C, O, M, W> Task<C, O, M, W>
where
    C: WorkspacesContext,
    O: Occupants + 'static,
    M: Merges + ForgeItems + 'static,
    W: OutsideProjects + 'static,
{
    /// Starts with `projects`, then takes one message or the end of one piece of work at a time until every handle is
    /// gone. The live state closes with it, also when it breaks off.
    async fn run(mut self, projects: StatedProjects, mut inbox: mpsc::UnboundedReceiver<Message>) {
        let _closing = self.publisher.close_on_drop();
        let sizes = Arc::clone(&self.sizes_publisher);
        let _closing_sizes = sizes.close_on_drop();
        let files = Arc::clone(&self.files_publisher);
        let _closing_files = files.close_on_drop();
        let layouts = Arc::clone(&self.layouts_publisher);
        let _closing_layouts = layouts.close_on_drop();
        self.read_layouts();
        self.take(projects.into());
        loop {
            tokio::select! {
                message = inbox.recv() => match message {
                    Some(message) => self.hear(message),
                    None => return,
                },
                Some(done) = self.work.join_next() => match done {
                    Ok(done) => self.done(*done),
                    Err(error) => {
                        // The request that waits for it would wait for good, and hold up all the others.
                        tracing::error!(%error, "work on the workspaces broke off, so they are unavailable");
                        return;
                    }
                },
            }
        }
    }

    /// Hands `request` to the workspaces, whose answer goes to who `waits`.
    fn ask(&mut self, asked_by: AskedBy, request: Request, waits: Waits) {
        let id = self.next_id();
        self.replies.insert(id, waits);
        self.take(Input::Asked {
            id,
            asked_by,
            request,
        });
    }

    fn hear(&mut self, message: Message) {
        match message {
            Message::Operation(actor, operation, reply) => match wire::asked(*operation) {
                Asked::Of(request) => self.ask(actor.into(), *request, Waits::Client(reply)),
                Asked::Clean { path } => self.clean(path, reply),
                Asked::LayOut(change) => self.lay_out(LayoutWork::Change(change, reply)),
            },
            Message::Start(asked_by, start, started) => {
                self.ask(asked_by, wire::start(*start), Waits::Host(started));
            }
            Message::Layouts(work) => self.lay_out(work),
            Message::ProjectRemoved(project) => self.take(Input::ProjectRemoved { project }),
            Message::SizesFollowed(project, followed) => {
                self.sizes.followed(&project, followed);
                self.measure_next();
            }
            Message::Sizes(project, answer) => {
                let _ = answer.send(self.sizes.snapshot(&project, self.run));
            }
            Message::Snapshot(answer) => {
                let _ = answer.send(Snapshot {
                    run: self.run,
                    revision: self.revision,
                    state: self.published.clone(),
                });
            }
            Message::ProjectsStated(stated) => self.take(stated.into()),
            Message::SearchDue => {
                self.take(Input::SearchDue);
                self.sizes.measure_again();
                self.measure_next();
                let steps = self.files.read_again();
                self.read(steps);
            }
            Message::FilesFollowed(path, followed) => {
                let step = self.files.followed(&path, followed);
                self.read(step);
            }
            Message::Files(path, answer) => {
                let _ = answer.send(self.files.snapshot(&path, self.run));
            }
            Message::FilesFound(path, reading, found) => {
                let change = self.files.found(&path, reading, found);
                self.publish_files(change);
            }
            Message::LookedAt => self.take(Input::LookedAt),
            Message::SearchNow => self.take(Input::SearchNow),
            Message::SearchOutsideDue => self.take(Input::OutsideDue),
            Message::SearchOutsideNow => self.take(Input::OutsideNow),
            Message::LeftIn(project, answer) => {
                // Whoever asked and went away takes no answer.
                let _ = answer.send(self.workspaces.left_in(&project));
            }
            Message::Claimed(answer) => {
                let _ = answer.send(self.workspaces.claimed());
            }
        }
    }

    fn done(&mut self, done: Done) {
        match done {
            Done::Input(input) => self.take(*input),
            Done::Removed { input, gone } => {
                for workspace in gone {
                    self.lay_out(LayoutWork::WorkspaceRemoved(workspace));
                }
                self.take(*input);
            }
            Done::LayoutsRead(kept) => {
                self.is_reading_layouts = false;
                match (&mut self.layouts, kept) {
                    (None, kept) => self.layouts = Some(ServedLayouts::read(kept)),
                    (Some(layouts), Ok(kept)) => {
                        let steps = layouts.read_again(kept);
                        self.carry_out_layouts(steps);
                    }
                    // Each change that waited is told so.
                    (Some(_), Err(_)) => {}
                }
                for work in std::mem::take(&mut self.waiting_for_layouts) {
                    self.lay_out_now(work);
                }
            }
            Done::LayoutSaved(workspace) => {
                if let Some(layouts) = &mut self.layouts {
                    let steps = layouts.saved(&workspace);
                    self.carry_out_layouts(steps);
                }
            }
            Done::Measured(path, directories) => {
                let changes = self.sizes.measured(&path, directories);
                self.publish_sizes(changes);
                self.measure_next();
            }
            Done::Cleaned(path, cleaned, reply) => {
                let changes = self.sizes.cleaned(&path);
                self.publish_sizes(changes);
                self.measure_next();
                let path = wire::readable(&path);
                let answer = match cleaned {
                    Ok(cleaned) => Ok(wire::cleaned(path, &cleaned)),
                    Err(error) => Err(CleanBuildDirectoriesError::NotCleaned {
                        path,
                        reason: error.reason,
                    }),
                };
                let _ = reply.send(Reply::of::<CleanBuildDirectories>(answer));
            }
        }
    }

    fn read_layouts(&mut self) {
        self.is_reading_layouts = true;
        let context = Arc::clone(&self.context);
        self.work.spawn(async move {
            let kept = context.stores().layouts().load().await;
            if let Err(error) = &kept {
                tracing::error!(%error, "every workspace has one pane, and no other layout is kept");
            }
            Box::new(Done::LayoutsRead(kept))
        });
    }

    /// Does `work` on the layouts, once they were read. When they could not be, a change has them read again first.
    fn lay_out(&mut self, work: LayoutWork) {
        let is_read = self.layouts.as_ref().is_some_and(ServedLayouts::is_read);
        if let LayoutWork::Change(change, _) = &work
            && !is_read
            && !self.is_reading_layouts
            && self.workspaces.check_kept(change.workspace()).is_ok()
        {
            self.read_layouts();
        }
        // Whoever follows them hears what is known by now, and the rest when it was read.
        let may_go_now = matches!(work, LayoutWork::Snapshot(_)) && self.layouts.is_some();
        if self.is_reading_layouts && !may_go_now {
            self.waiting_for_layouts.push(work);
        } else {
            self.lay_out_now(work);
        }
    }

    fn lay_out_now(&mut self, work: LayoutWork) {
        let Some(layouts) = &mut self.layouts else {
            return;
        };
        let steps = match work {
            LayoutWork::Snapshot(answer) => {
                let _ = answer.send(layouts.snapshot(self.run));
                return;
            }
            LayoutWork::SessionEnded(id) => layouts.session_ended(id),
            LayoutWork::SessionsRecorded(recorded) => layouts.sessions_recorded(recorded),
            LayoutWork::WorkspaceRemoved(workspace) => layouts.workspace_removed(&workspace),
            LayoutWork::Change(change, reply) => {
                let is_kept = self.workspaces.check_kept(change.workspace());
                let (answer, steps) = match is_kept {
                    Ok(()) => layouts.change(change, self.run),
                    Err(error) => (Err(crate::layouts::no_such_workspace(error)), Vec::new()),
                };
                self.carry_out_layouts(steps);
                // Each of the operations has the same answer and the same error.
                let _ = reply.send(Reply::of::<PlaceTab>(answer));
                return;
            }
        };
        self.carry_out_layouts(steps);
    }

    fn carry_out_layouts(&mut self, steps: Vec<LayoutStep>) {
        for step in steps {
            match step {
                LayoutStep::Publish(revision, change) => {
                    self.layouts_publisher
                        .publish(&EveryWorkspace {}, revision, change);
                }
                LayoutStep::Save(layout) => {
                    let context = Arc::clone(&self.context);
                    self.work.spawn(async move {
                        let saved = context.stores().layouts().save(&layout).await;
                        let workspace = layout.workspace().clone();
                        if let Err(error) = saved {
                            tracing::error!(%workspace, %error, "how its panes are laid out may be forgotten with this daemon");
                        }
                        Box::new(Done::LayoutSaved(workspace))
                    });
                }
            }
        }
    }

    /// Cleans the build directories of the worktree at `path`, when the tree has it.
    fn clean(&mut self, path: PathBuf, reply: oneshot::Sender<Reply>) {
        if !every_worktree_in(&self.published).contains(&path) {
            let error = CleanBuildDirectoriesError::UnknownWorktree { path };
            let _ = reply.send(Reply::of::<CleanBuildDirectories>(Err(error)));
            return;
        }
        let context = Arc::clone(&self.context);
        self.work.spawn(async move {
            let cleaned = context.checkouts().clean_build_directories(&path).await;
            Box::new(Done::Cleaned(path, cleaned, reply))
        });
    }

    /// Measures the next worktree, when one is to be and none is.
    fn measure_next(&mut self) {
        let Some(path) = self.sizes.next() else {
            return;
        };
        let context = Arc::clone(&self.context);
        self.work.spawn(async move {
            let measured = context.checkouts().measure_build_directories(&path).await;
            if let Err(error) = &measured {
                tracing::debug!(%error, "how much the build directories take is not known");
            }
            Box::new(Done::Measured(path, measured.ok().map(wire::directories)))
        });
    }

    fn publish_sizes(&self, changes: Vec<Published>) {
        for (project, revision, change) in changes {
            let name = BuildDirectoriesIn { project };
            self.sizes_publisher.publish(&name, revision, change);
        }
    }

    /// Begins and ends readings as `steps` say.
    fn read(&mut self, steps: impl IntoIterator<Item = files::Step>) {
        for step in steps {
            match step {
                files::Step::Stop { path } => {
                    self.readings.remove(&path);
                }
                files::Step::Read {
                    path,
                    reading,
                    before,
                } => {
                    let context = Arc::clone(&self.context);
                    let messages = self.messages.clone();
                    let worktree = path.clone();
                    let mut task = JoinSet::new();
                    task.spawn(async move {
                        let tell = |found| {
                            let found = Message::FilesFound(worktree.clone(), reading, found);
                            messages.upgrade().is_some_and(|it| it.send(found).is_ok())
                        };
                        read_files(context.checkouts(), &worktree, before, tell).await;
                    });
                    self.readings.insert(path, task);
                }
            }
        }
    }

    fn publish_files(&self, changes: impl IntoIterator<Item = files::Published>) {
        for (path, revision, change) in changes {
            self.files_publisher
                .publish(&FilesIn { path }, revision, change);
        }
    }

    fn next_id(&mut self) -> RequestId {
        self.next_request += 1;
        RequestId::new(self.next_request)
    }

    /// Hands `input` to the workspaces, carries out what follows, and asks to finish what was cut off before this
    /// daemon started, which they list until they are asked.
    fn take(&mut self, input: Input) {
        if let Input::Found {
            directory,
            checkouts,
        } = &input
        {
            for (path, reason) in self.unread.news(directory, checkouts) {
                tracing::warn!(path = %path.display(), reason, "what is there is not known");
            }
        }
        self.hand_over(input);
        while let Some(workspace) = self.cut_off() {
            tracing::info!(%workspace, "what was cut off of the workspace is finished");
            let id = self.next_id();
            self.hand_over(Input::Asked {
                id,
                asked_by: AskedBy::Nobody,
                request: Request::Finish { workspace },
            });
        }
    }

    fn cut_off(&self) -> Option<WorkspaceAddress> {
        let workspace = self.workspaces.unfinished().next()?;
        Some(workspace.parts().address.clone())
    }

    fn hand_over(&mut self, input: Input) {
        for output in self.workspaces.handle(input, Utc::now()) {
            self.carry_out(output);
        }
    }

    /// Carries out `output`. What it asks for is done elsewhere, and comes back as an input.
    fn carry_out(&mut self, output: Output) {
        let context = Arc::clone(&self.context);
        match output {
            Output::Load { project } => self.spawn(async move {
                let loaded = context.stores().workspaces().load(&project).await;
                Input::Loaded { project, loaded }
            }),
            Output::Search {
                directory,
                projects,
            } => self.spawn(async move {
                let checkouts = context.checkouts().find(&directory, &projects).await;
                Input::Found {
                    directory,
                    checkouts,
                }
            }),
            Output::SearchOutside => {
                let outside = Arc::clone(&self.outside);
                self.spawn(async move {
                    let found = outside.find().await;
                    if let Err(error) = &found {
                        tracing::warn!(%error, "the worktrees in no project stay as they were known");
                    }
                    Input::OutsideFound { found }
                });
            }
            Output::Save { id, workspace } => self.spawn(async move {
                let saved = context.stores().workspaces().save(&workspace).await;
                if let Err(error) = &saved {
                    tracing::error!(workspace = %workspace.parts().address, %error, "the workspace was not kept");
                }
                Input::Saved { id, saved }
            }),
            Output::Forget { id, workspace } => self.spawn_removal(async move {
                let forgotten = context.stores().workspaces().remove(&workspace).await;
                if let Err(error) = &forgotten {
                    tracing::error!(%workspace, %error, "the record of the workspace was not removed");
                }
                let gone = forgotten.is_ok().then_some(workspace);
                (Input::Forgotten { id, forgotten }, Vec::from_iter(gone))
            }),
            Output::Drop {
                project,
                workspaces,
            } => self.spawn_removal(async move {
                let store = context.stores().workspaces();
                let mut gone = Vec::new();
                for (workspace, clone) in workspaces {
                    match store.forget(&workspace, &clone).await {
                        Ok(()) => gone.push(workspace),
                        Err(error) => {
                            tracing::error!(%workspace, %error, "the workspace is there again when its project is");
                        }
                    }
                }
                (Input::Dropped { project }, gone)
            }),
            Output::ReadClone { id, path, within, places } => self.spawn(async move {
                let read = context.checkouts().work_in_clone(&path, &within, &places).await;
                Input::CloneRead { id, read }
            }),
            Output::RemoveClone { id, clone, within } => self.spawn(async move {
                let removed = context.checkouts().remove_clone(&clone, &within).await;
                Input::CloneRemoved { id, removed }
            }),
            Output::Resolve { id, paths } => self.spawn(async move {
                let resolved = context.checkouts().resolve(&paths).await;
                Input::PathsResolved { id, resolved }
            }),
            Output::ReadOccupants { id, directory } => {
                let occupants = Arc::clone(&self.occupants);
                self.spawn(async move {
                    let limit = context.occupants_within();
                    let occupants = OccupantsInTime { occupants: &*occupants, limit };
                    let occupants = occupants.within(&directory).await;
                    Input::OccupantsRead { id, occupants }
                });
            }
            Output::ReadOccupantsOf {
                id,
                workspace,
                premises,
            } => {
                let occupants = Arc::clone(&self.occupants);
                self.spawn(async move {
                    let limit = context.occupants_within();
                    let occupants = tokio::time::timeout(limit, occupants.of_workspace(&workspace, &premises))
                        .await
                        .unwrap_or_else(|_| {
                            let reason = format!("there was no answer within {limit:?}");
                            Err(ReadOccupantsError { reason })
                        });
                    Input::OccupantsOfRead { id, occupants }
                });
            }
            Output::EndOccupants {
                id,
                asked_by,
                directory,
                named,
            } => {
                let occupants = Arc::clone(&self.occupants);
                self.spawn(async move {
                    let limit = context.occupants_within();
                    let ended = tokio::time::timeout(limit, occupants.end(&asked_by, &directory, &named))
                        .await
                        .unwrap_or_else(|_| {
                            let reason = format!("what runs there did not end within {limit:?}");
                            Err(EndOccupantsError { reason })
                        });
                    Input::OccupantsEnded { id, ended }
                });
            }
            Output::Clone { url, path } => self.spawn(async move {
                let cloned = context.checkouts().make_clone(&url, &path).await;
                Input::Cloned { path, cloned }
            }),
            Output::ReadTaken {
                id,
                clones,
                folder,
                compare,
            } => self.spawn(async move {
                let taken = context.checkouts().taken(&clones, &folder, &compare).await;
                Input::TakenRead { id, taken }
            }),
            Output::LookUp {
                id,
                number,
                repositories,
                ask,
            } => {
                let forges = Arc::clone(&self.forges);
                self.spawn(async move {
                    let limit = context.look_up_within();
                    let found = look_up(&*forges, number, repositories, ask, limit).await;
                    Input::LookedUp { id, found }
                });
            }
            Output::FindTitles {
                id,
                words,
                repositories,
                ask,
            } => {
                let forges = Arc::clone(&self.forges);
                self.spawn(async move {
                    let asked = forges.titles(&words, &repositories, ask);
                    let found = tokio::time::timeout(context.look_up_within(), asked).await;
                    let found = found.unwrap_or_default();
                    Input::TitlesFound { id, found }
                });
            }
            Output::FetchBranch { id, clones, branch } => self.spawn(async move {
                let fetched = fetch_branch(context.checkouts(), &clones, &branch).await;
                Input::BranchFetched { id, fetched }
            }),
            Output::MakeWorktrees {
                id,
                worktrees,
                if_one_fails,
            } => {
                let occupants = Arc::clone(&self.occupants);
                self.spawn(async move {
                    let limit = context.occupants_within();
                    let occupants = OccupantsInTime { occupants: &*occupants, limit };
                    let made = make(context.checkouts(), &occupants, &worktrees, &if_one_fails).await;
                    Input::WorktreesMade { id, made }
                });
            }
            Output::Withdraw { id, workspace } => self.spawn_removal(async move {
                let forgotten = context.stores().workspaces().withdraw(&workspace).await;
                if let Err(error) = &forgotten {
                    tracing::error!(%workspace, %error, "the workspace was not made, and is still kept");
                }
                let gone = forgotten.is_ok().then_some(workspace);
                (Input::Forgotten { id, forgotten }, Vec::from_iter(gone))
            }),
            Output::ReadWork {
                id,
                worktrees,
                within,
                places,
            } => self.spawn(async move {
                let work = read_work(context.checkouts(), &worktrees, &within, &places).await;
                Input::WorkRead { id, work }
            }),
            Output::AskMerged { id, branches } => {
                let merges = Arc::clone(&self.forges);
                self.spawn(async move {
                    let merged = ask_merged(merges, branches, context.merges_within()).await;
                    Input::MergedTold { id, merged }
                });
            }
            Output::Enroll {
                id,
                workspace,
                directory,
            } => {
                let occupants = Arc::clone(&self.occupants);
                self.spawn(async move {
                    let limit = context.occupants_within();
                    let enrolling = occupants.enroll(&workspace, &directory);
                    let enrolled = tokio::time::timeout(limit, enrolling)
                        .await
                        .unwrap_or_else(|_| {
                            let reason = format!("it was not kept within {limit:?}");
                            Err(EnrollError { reason })
                        });
                    if let Err(error) = &enrolled {
                        tracing::error!(%workspace, %error, "what runs in the adopted workspace is not part of it yet");
                    }
                    Input::Enrolled { id, enrolled }
                });
            }
            Output::Vacate {
                id,
                asked_by,
                workspace,
                premises,
                may_end,
                caller,
            } => {
                let occupants = Arc::clone(&self.occupants);
                self.spawn(async move {
                    let limit = context.occupants_within();
                    let caller = caller.as_ref();
                    let vacating = occupants.vacate(&asked_by, &workspace, &premises, &may_end, caller);
                    let vacated = tokio::time::timeout(limit, vacating)
                        .await
                        .unwrap_or_else(|_| {
                            let reason = format!("what runs there did not end within {limit:?}");
                            Err(VacateError::NotAllEnded { reason })
                        });
                    if let Err(error) = &vacated {
                        tracing::error!(%workspace, %error, "something still runs in the workspace, so its worktrees stay");
                    }
                    Input::Vacated { id, vacated }
                });
            }
            Output::RemoveWorktrees {
                id,
                worktrees,
                within,
                directory_above,
            } => self.spawn(async move {
                let checkouts = context.checkouts();
                let failed = remove(checkouts, &worktrees, &within).await;
                let none_stayed = failed.iter().all(RemoveWorktreeError::is_only_forgotten);
                let left = match directory_above.filter(|_| none_stayed) {
                    Some(directory) => checkouts.remove_if_empty(&directory).await,
                    None => None,
                };
                Input::WorktreesRemoved { id, failed, left }
            }),
            Output::Emit(event) => {
                if let WorkspacesEvent::TreeStated { tree, .. } = &event {
                    self.publish(wire::tree(tree));
                }
                // Nobody may take the events: the workspaces go on.
                let _ = self.emitted.send(event);
            }
            Output::Answer { id, answer } => self.answer(id, answer),
        }
    }

    fn spawn(&mut self, work: impl Future<Output = Input> + Send + 'static) {
        self.work
            .spawn(async move { Box::new(Done::Input(Box::new(work.await))) });
    }

    /// The same, for `work` that removes records of workspaces, and returns those that are gone.
    fn spawn_removal(
        &mut self,
        work: impl Future<Output = (Input, Vec<WorkspaceAddress>)> + Send + 'static,
    ) {
        self.work.spawn(async move {
            let (input, gone) = work.await;
            Box::new(Done::Removed {
                input: Box::new(input),
                gone,
            })
        });
    }

    /// Publishes each part of the tree that is another one than when this was last called.
    fn publish(&mut self, now: Tree) {
        for change in self.published.changes_to(&now) {
            self.revision = self.revision.next();
            self.publisher.publish(self.revision, change);
        }
        let changes = self.sizes.listed(&now);
        let (steps, files) = self.files.listed(every_worktree_in(&now));
        self.read(steps);
        self.publish_files(files);
        self.published = now;
        self.publish_sizes(changes);
        self.measure_next();
    }

    /// Hands `answer` to whoever asked, or logs it: what was cut off is finished for nobody.
    fn answer(&mut self, id: RequestId, answer: Answer) {
        let Some(waits) = self.replies.remove(&id) else {
            match answer {
                Answer::Started(Err(error)) => {
                    tracing::warn!(%error, "a workspace that was cut off is not finished");
                }
                Answer::Ended(Err(error)) => {
                    tracing::warn!(%error, "a workspace that was cut off is not finished");
                }
                Answer::RepositoryAdded(Err(error)) => {
                    tracing::warn!(%error, "a repository that was being added is not there yet");
                }
                Answer::Started(Ok(workspace))
                | Answer::RepositoryAdded(Ok(workspace))
                | Answer::Ended(Ok(workspace)) => {
                    tracing::info!(workspace = %workspace.parts().address, "the workspace is finished");
                }
                Answer::Adopted(_)
                | Answer::Proposed(_)
                | Answer::Branches(_)
                | Answer::EndedNoting { .. }
                | Answer::NothingToFinish { .. }
                | Answer::Renamed(_)
                | Answer::Forgotten(_)
                | Answer::Removed(_) => {}
            }
            return;
        };
        let listed = |workspace| wire::workspace(&self.workspaces.listed(&workspace));
        let reply = match waits {
            Waits::Client(reply) => reply,
            Waits::Host(host) => {
                if let Answer::Started(started) = answer {
                    // A host that stopped waiting is gone.
                    let _ = host.send(started.map(listed).map_err(wire::start_error));
                }
                return;
            }
        };
        let answered = match answer {
            Answer::Started(started) => {
                Reply::of::<StartWorkspace>(started.map(listed).map_err(wire::start_error))
            }
            Answer::RepositoryAdded(added) => {
                Reply::of::<AddRepository>(added.map(listed).map_err(wire::add_error))
            }
            Answer::Proposed(proposed) => Reply::of::<ProposeWorkspace>(
                proposed.map(wire::proposals).map_err(wire::start_error),
            ),
            Answer::Branches(listed) => {
                Reply::of::<ListBranches>(listed.map(wire::branches).map_err(wire::start_error))
            }
            Answer::Adopted(adopted) => {
                Reply::of::<AdoptWorktree>(adopted.map(listed).map_err(wire::adopt_error))
            }
            Answer::Renamed(renamed) => {
                Reply::of::<RenameWorkspace>(renamed.map(listed).map_err(wire::rename_error))
            }
            // Archiving has the same answer and the same error.
            Answer::Ended(ended) => {
                let ended = ended.map(|workspace| Ended {
                    workspace: listed(workspace),
                    nothing_at: Vec::new(),
                    files_at: Vec::new(),
                    merged: Vec::new(),
                    left: None,
                });
                Reply::of::<RemoveWorkspace>(ended.map_err(wire::end_error))
            }
            Answer::EndedNoting {
                workspace,
                nothing_at,
                files_at,
                merged,
                left,
            } => {
                if !nothing_at.is_empty() {
                    tracing::warn!(workspace = %workspace.parts().address, ?nothing_at, "the workspace ended, and nothing was found there");
                }
                Reply::of::<RemoveWorkspace>(Ok(Ended {
                    workspace: listed(workspace),
                    nothing_at: nothing_at.iter().map(|path| wire::readable(path)).collect(),
                    files_at: files_at.iter().map(|path| wire::readable(path)).collect(),
                    merged: wire::merged_worktrees(&merged),
                    left: left.map(wire::left_behind),
                }))
            }
            Answer::Forgotten(forgotten) => {
                let forgotten = forgotten.map(|workspace| Forgotten { workspace });
                Reply::of::<ForgetWorkspace>(forgotten.map_err(wire::forget_error))
            }
            // Removing a clone has the same answer and the same error.
            Answer::Removed(removed) => {
                Reply::of::<RemoveWorktree>(removed.map(wire::removed).map_err(wire::remove_error))
            }
            // No operation asks to finish.
            Answer::NothingToFinish { .. } => Reply::unavailable(),
        };
        // A client that stopped waiting is gone.
        let _ = reply.send(answered);
    }
}

/// The occupants, who have `limit` to answer.
struct OccupantsInTime<'a, O> {
    occupants: &'a O,
    limit: Duration,
}

impl<O: Occupants> OccupantsInTime<'_, O> {
    /// What komrade runs in `directory`.
    async fn within(&self, directory: &Path) -> Result<BTreeSet<Occupant>, ReadOccupantsError> {
        let limit = self.limit;
        let read = tokio::time::timeout(limit, self.occupants.within(directory)).await;
        read.unwrap_or_else(|_| {
            let reason = format!("there was no answer within {limit:?}");
            Err(ReadOccupantsError { reason })
        })
    }
}

/// Makes `worktrees` one after another, up to the first that fails, and does with those before it what `if_one_fails`
/// says.
async fn make(
    checkouts: &impl Checkouts,
    occupants: &OccupantsInTime<'_, impl Occupants>,
    worktrees: &[WorktreeToMake],
    if_one_fails: &IfOneFails,
) -> Result<(), WorktreesNotMade> {
    let mut made = Vec::new();
    for worktree in worktrees {
        match checkouts.make(worktree).await {
            Ok(it) => made.push((worktree, it)),
            Err(error) => {
                let (left, directory) = match if_one_fails {
                    IfOneFails::TakeBack {
                        within,
                        directory_above,
                    } => {
                        take_back(
                            checkouts,
                            occupants,
                            &made,
                            within,
                            directory_above.as_deref(),
                        )
                        .await
                    }
                    IfOneFails::Keep => (Vec::new(), None),
                };
                return Err(WorktreesNotMade {
                    error,
                    left,
                    directory: directory.map(Box::new),
                });
            }
        }
    }
    Ok(())
}

/// Takes back the worktrees that were `made`, the last one first, then `directory_above` when nothing is left in it,
/// and says what stays of both.
async fn take_back(
    checkouts: &impl Checkouts,
    occupants: &OccupantsInTime<'_, impl Occupants>,
    made: &[(&WorktreeToMake, MadeWorktree)],
    within: &Path,
    directory_above: Option<&Path>,
) -> (Vec<TakeBackError>, Option<LeftBehind>) {
    let mut left = Vec::new();
    let mut occupied = None;
    for (worktree, made) in made.iter().rev() {
        // Asked for each: taking one back takes its time, and somebody may open a session meanwhile. When one stays, the
        // others stay for the same reason, and nobody waits for the answer again.
        if occupied.is_none() {
            let there = occupants.within(directory_above.unwrap_or(&worktree.path));
            occupied = Occupied::while_there(there.await);
        }
        left.extend(match occupied.clone() {
            Some(error) => Some(TakeBackError::InUse {
                path: worktree.path.clone(),
                error,
            }),
            None => checkouts.take_back(worktree, made, within).await.err(),
        });
    }
    let Some(directory) = directory_above else {
        return (left, None);
    };
    if occupied.is_none() {
        occupied = Occupied::while_there(occupants.within(directory).await);
    }
    // With something in it that this start did not make, or under a session, it stays. Its name is then taken for the
    // next start, until somebody removes it.
    let directory = match occupied {
        // The first worktree may have failed before there was a directory.
        Some(error) => checkouts.is_there(directory).await.then(|| LeftBehind {
            path: directory.into(),
            reason: error.to_string(),
        }),
        None => checkouts.remove_if_empty(directory).await,
    };
    (left, directory)
}

/// The work in each of `worktrees`, or why that is not known.
async fn read_work(
    checkouts: &impl Checkouts,
    worktrees: &[PathBuf],
    within: &Path,
    places: &BTreeMap<PathBuf, WorkspaceAddress>,
) -> Vec<Result<WorkAt, ReadWorktreeError>> {
    let mut work = Vec::new();
    for path in worktrees {
        work.push(checkouts.work_in(path, within, places).await);
    }
    work
}

/// What has `number` in each of `repositories`, asked for `limit` at most.
async fn look_up(
    forges: &impl ForgeItems,
    number: ItemNumber,
    repositories: BTreeSet<Repository>,
    ask: AskForge,
    limit: Duration,
) -> BTreeMap<Repository, LookedUp> {
    let asked = tokio::time::timeout(limit, forges.look_up(number, &repositories, ask)).await;
    let reason = match asked {
        Ok(found) if repositories.iter().all(|it| found.contains_key(it)) => return found,
        Ok(_) => "the forges do not say".to_owned(),
        Err(_) => format!("there was no answer within {limit:?}"),
    };
    let not_answered = |repository| {
        let reason = reason.clone();
        (repository, LookedUp::NotAnswered { reason })
    };
    repositories.into_iter().map(not_answered).collect()
}

/// Fetches `branch` into each of `clones`, up to the first that fails.
async fn fetch_branch(
    checkouts: &impl Checkouts,
    clones: &[PathBuf],
    branch: &BranchName,
) -> Result<(), FetchBranchError> {
    for clone in clones {
        checkouts.fetch_branch(clone, branch).await?;
    }
    Ok(())
}

/// Whether each of `branches` was merged, asked side by side, for `limit` at most.
async fn ask_merged<M: Merges + 'static>(
    merges: Arc<M>,
    branches: BTreeMap<PathBuf, BranchAt>,
    limit: Duration,
) -> BTreeMap<PathBuf, MergedAt> {
    let mut asked = JoinSet::new();
    for (path, branch) in branches {
        let merges = Arc::clone(&merges);
        asked.spawn(async move {
            let merged = tokio::time::timeout(limit, merges.merged_at(&branch))
                .await
                .unwrap_or_else(|_| MergedAt::NotAnswered {
                    reason: format!("there was no answer within {limit:?}"),
                });
            (path, merged)
        });
    }
    asked.join_all().await.into_iter().collect()
}

/// Removes `worktrees` one after another, up to the first that stays, and says why each did not go. When nothing is
/// found at the place of one, the others go all the same.
async fn remove(
    checkouts: &impl Checkouts,
    worktrees: &[WorktreeToRemove],
    within: &Path,
) -> Vec<RemoveWorktreeError> {
    let mut failed = Vec::new();
    for worktree in worktrees {
        if let Err(error) = checkouts.remove(worktree, within).await {
            let stays = !error.is_only_forgotten();
            failed.push(error);
            if stays {
                break;
            }
        }
    }
    failed
}

/// Hands `tell` the files that git tracks in the worktree at `path` when they are others than `before`, now and each
/// time its index was written, until nobody takes them.
async fn read_files(
    checkouts: &impl Checkouts,
    path: &Path,
    mut before: Arc<FileList>,
    tell: impl Fn(Found) -> bool,
) {
    let mut index = match checkouts.index(path).await {
        Ok(index) => index,
        Err(error) => {
            let now = Arc::new(wire::files(Err(error)));
            Found::compared(&before, &now).map(tell);
            return;
        }
    };
    loop {
        let now = Arc::new(wire::files(index.files().await));
        if !Found::compared(&before, &now).is_none_or(&tell) {
            return;
        }
        before = now;
        index.changed().await;
    }
}
