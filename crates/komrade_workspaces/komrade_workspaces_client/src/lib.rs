//! A typed client of workspaces on the control plane: one method for each operation, the tree as it is now, and the
//! live stream of it.
//!
//! It re-exports the types of `komrade_workspaces_api` that its methods name, so its callers depend on it alone.
//!
//! ```no_run
//! use komrade_control_client::{ControlClient, ControlClientConfiguration};
//! use komrade_workspaces_client::{AdoptWorktree, WorkspacesClient};
//!
//! # async fn adopt() {
//! let configuration = ControlClientConfiguration::new("/run/user/1000/komrade/daemon.sock");
//! let control = ControlClient::new(configuration).expect("a client");
//! let workspaces = WorkspacesClient::new(control);
//! let path = "/git/kp/0.19/authz".into();
//! match workspaces.adopt_worktree(AdoptWorktree { path, name: None }).await {
//!     Ok(Ok(workspace)) => println!("adopted {}", workspace.address),
//!     Ok(Err(refused)) => println!("{refused}"),
//!     Err(unsent) => println!("{unsent}"),
//! }
//! # }
//! ```
//!
//! # IO
//!
//! It does none of its own: it calls `komrade_control_client`.

use std::time::Duration;

use backon::ExponentialBuilder;
use komrade_control_client::{
    ControlClient, LiveStream, SendError, StreamError, SubjectStream, SubjectStreamError,
};

pub use komrade_control_api::StreamMessage;
pub use komrade_workspaces_api::{
    AddRepository, AddRepositoryError, AdoptWorktree, AdoptWorktreeError, ArchiveWorkspace,
    AskForge, BranchIn, BranchesToStartFrom, BuildDirectories, BuildDirectoriesIn, BuildDirectory,
    BuildSize, BuildSizeChange, BuildSizes, Caller, ChangeLayoutError, CleanBuildDirectories,
    CleanBuildDirectoriesError, Cleaned, CloseTab, Consent, Contents, Direction, Discovered,
    EndWorkspaceError, Ended, EveryWorkspace, FileList, FileListChange, FilesIn, FirstSession,
    Folder, ForgeItem, ForgetWorkspace, ForgetWorkspaceError, Forgotten, InConfiguredProject,
    IssueState, ItemKind, LaidOut, LayoutChange, LayoutList, LeftBehind, ListBranches, Lobby,
    MergedAt, MergedWorktree, NestedRepository, NestedWork, OutsideWorktree, Pane, PaneId, PaneTab,
    PaneTree, PlaceTab, Placement, ProjectStatus, ProjectTree, Proposal, Proposals,
    ProposeWorkspace, PullRequestState, RemoveClone, RemoveWorkspace, RemoveWorktree,
    RemoveWorktreeError, Removed, RenameWorkspace, RenameWorkspaceError, RepositoryBranches,
    SessionThere, ShareSplit, Split, SplitId, Standing, StartOn, StartWorkspace,
    StartWorkspaceError, TabPlace, Timestamp, ToGiveUp, Tree, TreeChange, TreeSearch, Unfinished,
    UnfinishedEnd, UnfinishedWork, Unknown, UnreadableWorkspace, Way, WorkToLose, Workspace,
    WorkspaceLayout, WorkspaceLayouts, WorkspaceRepository, Workspaces, Worktree, WorktreeFiles,
    WorktreeKind,
};
pub use komrade_workspaces_api::{
    BranchName, FolderName, MachineName, ProjectName, Repository, SessionId, WorkspaceAddress,
    WorkspaceName,
};

const READING_TRIES: usize = 10;
const READING_FIRST_WAIT: Duration = Duration::from_millis(200);
const READING_LONGEST_WAIT: Duration = Duration::from_secs(3);

/// How often, and after which waits, a question is asked again that was refused with [`StartWorkspaceError::NotLoaded`]:
/// the daemon reads the workspaces of a project when it starts.
pub fn while_it_reads() -> ExponentialBuilder {
    ExponentialBuilder::default()
        .with_min_delay(READING_FIRST_WAIT)
        .with_max_delay(READING_LONGEST_WAIT)
        .with_max_times(READING_TRIES)
}

/// The live stream of workspaces: a snapshot of the tree, then what each part of it is now.
pub type TreeStream = LiveStream<Workspaces>;

/// The stream of the build directories in one project: what they take as far as it is known, then what each worktree's
/// take now.
pub type BuildDirectoriesStream = SubjectStream<BuildDirectories>;

/// The stream of the files of one worktree.
pub type WorktreeFilesStream = SubjectStream<WorktreeFiles>;

/// The stream of how the panes of every workspace are laid out.
pub type LayoutsStream = SubjectStream<WorkspaceLayouts>;

/// A client of workspaces, over a client of the control plane. A clone shares its connections.
#[derive(Debug, Clone)]
pub struct WorkspacesClient {
    control: ControlClient,
}

impl WorkspacesClient {
    pub fn new(control: ControlClient) -> Self {
        Self { control }
    }

    /// Opens the live stream of the tree, which starts with a snapshot.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow`] says.
    pub async fn follow(&self) -> Result<TreeStream, StreamError> {
        self.control
            .follow::<Workspaces>()
            .await
            .map_err(|error| (*error).clone())
    }

    /// The tree as it is now.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::snapshot`] says.
    pub async fn tree(&self) -> Result<Tree, StreamError> {
        let tree = self.control.snapshot::<Workspaces>().await;
        tree.map_err(|error| (*error).clone())
    }

    /// Starts a workspace, and waits until its worktrees are made.
    ///
    /// That takes minutes when the machine clones a repository first, so the client of the control plane needs a
    /// request timeout that is as long. When it gives up, the daemon goes on, and the tree says what comes of it.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn start_workspace(
        &self,
        start: StartWorkspace,
    ) -> Result<Result<Workspace, StartWorkspaceError>, SendError> {
        self.control
            .send(start)
            .await
            .map_err(|error| (*error).clone())
    }

    /// What a workspace would be, before it is started. Nothing changes.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn propose_workspace(
        &self,
        propose: ProposeWorkspace,
    ) -> Result<Result<Proposals, StartWorkspaceError>, SendError> {
        self.control
            .send(propose)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Which branches a new workspace can start from.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn list_branches(
        &self,
        list: ListBranches,
    ) -> Result<Result<BranchesToStartFrom, StartWorkspaceError>, SendError> {
        self.control
            .send(list)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Adds another repository of its project to a workspace, and waits until its worktree is made: for as long as
    /// [`start_workspace`](Self::start_workspace) does.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn add_repository(
        &self,
        add: AddRepository,
    ) -> Result<Result<Workspace, AddRepositoryError>, SendError> {
        self.control
            .send(add)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Makes a discovered worktree a workspace.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn adopt_worktree(
        &self,
        adopt: AdoptWorktree,
    ) -> Result<Result<Workspace, AdoptWorktreeError>, SendError> {
        self.control
            .send(adopt)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Gives a workspace another title. Its name stays.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn rename_workspace(
        &self,
        rename: RenameWorkspace,
    ) -> Result<Result<Workspace, RenameWorkspaceError>, SendError> {
        self.control
            .send(rename)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Removes the worktrees of a workspace, and keeps its branches and its record.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn archive_workspace(
        &self,
        archive: ArchiveWorkspace,
    ) -> Result<Result<Ended, EndWorkspaceError>, SendError> {
        self.control
            .send(archive)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Removes the worktrees and the record of a workspace. Its name stays taken.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn remove_workspace(
        &self,
        remove: RemoveWorkspace,
    ) -> Result<Result<Ended, EndWorkspaceError>, SendError> {
        self.control
            .send(remove)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Drops the record of a workspace that cannot be read, and touches nothing else of it. Its name stays taken.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn forget_workspace(
        &self,
        forget: ForgetWorkspace,
    ) -> Result<Result<Forgotten, ForgetWorkspaceError>, SendError> {
        self.control
            .send(forget)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Removes a discovered linked worktree, which is no workspace. Its branch stays in its clone.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn remove_worktree(
        &self,
        remove: RemoveWorktree,
    ) -> Result<Result<Removed, RemoveWorktreeError>, SendError> {
        self.control
            .send(remove)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Removes a whole discovered clone, which is no workspace, with every branch in it. Have me type its name first.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn remove_clone(
        &self,
        remove: RemoveClone,
    ) -> Result<Result<Removed, RemoveWorktreeError>, SendError> {
        self.control
            .send(remove)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Removes the build directories of a worktree that git ignores.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn clean_build_directories(
        &self,
        clean: CleanBuildDirectories,
    ) -> Result<Result<Cleaned, CleanBuildDirectoriesError>, SendError> {
        self.control
            .send(clean)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Opens the stream of what the build directories that `name` names take. They are measured for as long
    /// as somebody follows them, so look at them only while I see them.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow_subject`] says. The stream of a project that the daemon is not the hub of opens, and
    /// ends with `SubjectStreamError::NotKnown`.
    pub async fn follow_build_directories(
        &self,
        name: &BuildDirectoriesIn,
    ) -> Result<BuildDirectoriesStream, SubjectStreamError> {
        self.control
            .follow_subject::<BuildDirectories>(name)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Opens the stream of the files that git tracks in the worktree that `name` names. Its index is read and watched
    /// for as long as somebody follows it, so follow it only while I look at them.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow_subject`] says. The stream of a path that is no worktree of the tree opens, and ends
    /// with `SubjectStreamError::NotKnown`.
    pub async fn follow_worktree_files(
        &self,
        name: &FilesIn,
    ) -> Result<WorktreeFilesStream, SubjectStreamError> {
        self.control
            .follow_subject::<WorktreeFiles>(name)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Opens a tab, opens one again that was closed, or moves one.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn place_tab(
        &self,
        place: PlaceTab,
    ) -> Result<Result<LaidOut, ChangeLayoutError>, SendError> {
        self.control
            .send(place)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Closes a tab. A session runs on without it.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn close_tab(
        &self,
        close: CloseTab,
    ) -> Result<Result<LaidOut, ChangeLayoutError>, SendError> {
        self.control
            .send(close)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Gives the first part of a split another share of it.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn share_split(
        &self,
        share: ShareSplit,
    ) -> Result<Result<LaidOut, ChangeLayoutError>, SendError> {
        self.control
            .send(share)
            .await
            .map_err(|error| (*error).clone())
    }

    /// Opens the stream of how the panes of every workspace are laid out.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow_subject`] says: also of a daemon that is older than this.
    pub async fn follow_layouts(&self) -> Result<LayoutsStream, SubjectStreamError> {
        self.control
            .follow_subject::<WorkspaceLayouts>(&EveryWorkspace {})
            .await
            .map_err(|error| (*error).clone())
    }
}
