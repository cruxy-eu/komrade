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

use komrade_control_api::StreamMessage;
use komrade_control_client::{ControlClient, LiveStream, SendError, StreamError};

pub use komrade_workspaces_api::{
    AdoptWorktree, AdoptWorktreeError, ArchiveWorkspace, Consent, Contents, Discovered,
    EndWorkspaceError, Ended, FactoryStatus, FactoryTree, FirstSession, Folder, MergedAt,
    MergedWorktree, Placement, RemoveWorkspace, StartWorkspace, StartWorkspaceError, Timestamp,
    ToGiveUp, Tree, TreeChange, Unfinished, UnfinishedWork, Unknown, WorkToLose, Workspace,
    WorkspaceRepository, Workspaces, Worktree, WorktreeKind,
};
pub use komrade_workspaces_api::{
    BranchName, FactoryName, FolderName, MachineName, Repository, WorkspaceAddress, WorkspaceName,
};

/// The live stream of workspaces: a snapshot of the tree, then what each part of it is now.
pub type TreeStream = LiveStream<Workspaces>;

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

    /// The tree as it is now: the snapshot of the live state, after which the stream is closed.
    ///
    /// # Errors
    ///
    /// [`StreamError`] when the live state could not be followed, or did not start with a snapshot.
    pub async fn tree(&self) -> Result<Tree, StreamError> {
        let mut stream = self.follow().await?;
        let first = stream.next().await.map_err(|error| (*error).clone());
        stream.close().await;
        match first? {
            StreamMessage::Snapshot(snapshot) => Ok(snapshot.state),
            _ => Err(StreamError::Unreadable),
        }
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
}
