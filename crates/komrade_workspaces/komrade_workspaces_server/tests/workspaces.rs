//! The workspaces on a control server of their own, spoken to through their client, as the CLI does.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use komrade_control_api::{RunId, StreamMessage};
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_kernel::{BranchName, MachineName, RemoteUrl};
use komrade_workspaces::{
    self as core, BranchNaming, Checkouts, FoundCheckouts, FoundWorktree, HubFactory,
    MakeCloneError, MakeWorktreeError, MemoryWorkspaceStores, ReadTakenError, ReadWorktreeError,
    RemoveWorktreeError, Taken, WorkAt, WorkspaceDir, WorkspaceStore, WorkspaceStores,
    WorkspacesEvent, WorktreeToMake,
};
use komrade_workspaces_client::{
    AdoptWorktree, ArchiveWorkspace, EndWorkspaceError, FactoryStatus, IfWorkIsLost, Placement,
    RemoveWorkspace, StartWorkspace, StartWorkspaceError, Tree, UnfinishedWork, WorkToLose,
    Workspace, WorkspacesClient, WorktreeKind,
};
use komrade_workspaces_server::{WorkspacesContext, WorkspacesEvents, WorkspacesServer};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::sync::Notify;

const PLATFORM: &str = "github.com/acme/platform";
const DOCS: &str = "github.com/acme/docs";

/// After this a test fails, instead of waiting for good.
const LONG_ENOUGH: Duration = Duration::from_secs(10);

/// The worktrees of a machine, in memory.
#[derive(Default)]
struct Disk {
    worktrees: Mutex<Vec<FoundWorktree>>,
    /// The files that are not committed in each worktree.
    uncommitted: Mutex<BTreeMap<PathBuf, usize>>,
    /// Why no worktree can be made, when none can.
    is_full: Mutex<Option<String>>,
    /// How often a worktree was asked for.
    tries: Mutex<usize>,
    /// Says that a clone was asked for.
    clone_asked: Notify,
    /// Says that a search looked in a directory.
    looked: Notify,
    /// Whoever holds it holds up each clone.
    cloning: tokio::sync::Mutex<()>,
    /// Whoever holds it holds up each search, once that looked.
    searching: tokio::sync::Mutex<()>,
}

fn held<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state.lock().expect("no test panicked with it")
}

fn found(
    path: &Path,
    of: &RemoteUrl,
    branch: &BranchName,
    kind: core::WorktreeKind,
) -> FoundWorktree {
    FoundWorktree {
        path: path.into(),
        origin: Some(of.clone()),
        branch: Some(branch.clone()),
        kind,
    }
}

impl Checkouts for Disk {
    async fn find(&self, directory: &Path) -> FoundCheckouts {
        let mut worktrees = held(&self.worktrees).clone();
        worktrees.retain(|worktree| worktree.path.starts_with(directory));
        self.looked.notify_one();
        let _until_let_go = self.searching.lock().await;
        FoundCheckouts {
            worktrees,
            bare_clones: vec![],
        }
    }

    async fn taken(&self, _: &[PathBuf], _: &Path) -> Result<Taken, ReadTakenError> {
        Ok(Taken::default())
    }

    async fn make_clone(
        &self,
        url: &RemoteUrl,
        path: &Path,
    ) -> Result<Option<BranchName>, MakeCloneError> {
        self.clone_asked.notify_one();
        let _until_let_go = self.cloning.lock().await;
        let main: BranchName = "main".parse().expect("a branch");
        let clone = found(path, url, &main, core::WorktreeKind::Clone);
        held(&self.worktrees).push(clone);
        Ok(Some(main))
    }

    async fn make(&self, worktree: &WorktreeToMake) -> Result<(), MakeWorktreeError> {
        *held(&self.tries) += 1;
        if let Some(reason) = held(&self.is_full).clone() {
            let path = worktree.path.clone();
            return Err(MakeWorktreeError::NotMade { path, reason });
        }
        let mut worktrees = held(&self.worktrees);
        let clone = worktrees.iter().find(|it| it.path == worktree.clone);
        let origin = clone.and_then(|it| it.origin.clone()).expect("a clone");
        worktrees.push(found(
            &worktree.path,
            &origin,
            &worktree.branch,
            core::WorktreeKind::Linked,
        ));
        Ok(())
    }

    async fn work_in(&self, path: &Path, _: &Path) -> Result<WorkAt, ReadWorktreeError> {
        let worktrees = held(&self.worktrees);
        let there = worktrees.iter().find(|it| it.path == path);
        Ok(WorkAt {
            path: path.into(),
            repository: there.and_then(|it| it.repository().cloned()),
            branch: there.and_then(|it| it.branch.clone()),
            work: core::WorkToLose {
                uncommitted: held(&self.uncommitted).get(path).copied().unwrap_or(0),
                unpushed: 0,
            },
            holds: None,
        })
    }

    async fn remove(
        &self,
        path: &Path,
        _: &Path,
        _: core::IfWorkIsLost,
    ) -> Result<(), RemoveWorktreeError> {
        held(&self.worktrees).retain(|worktree| worktree.path != path);
        Ok(())
    }

    async fn remove_if_empty(&self, _: &Path) {}
}

/// What outlives a daemon: what it kept, and the worktrees of its machine.
#[derive(Default)]
struct Machine {
    stores: MemoryWorkspaceStores,
    disk: Disk,
}

struct Parts(Arc<Machine>);

impl WorkspacesContext for Parts {
    type Stores = MemoryWorkspaceStores;
    type Checkouts = Disk;

    fn stores(&self) -> &MemoryWorkspaceStores {
        &self.0.stores
    }

    fn checkouts(&self) -> &Disk {
        &self.0.disk
    }

    fn this_machine(&self) -> MachineName {
        "laptop".parse().expect("a machine name")
    }

    fn branch_naming(&self) -> BranchNaming {
        BranchNaming::default()
    }
}

/// The workspaces of a daemon on `machine`, on a control server of its own, on a Unix socket in a directory of the
/// test's own.
struct Daemon {
    machine: Arc<Machine>,
    workspaces: WorkspacesServer,
    client: WorkspacesClient,
    events: WorkspacesEvents,
    _server: ControlServer,
    _dir: TempDir,
}

impl Daemon {
    fn on(machine: Arc<Machine>, factories: Vec<HubFactory>) -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        let socket = dir.path().join("daemon.sock");
        let parts = Parts(Arc::clone(&machine));
        let (workspaces, events) =
            WorkspacesServer::start(parts, factories, RunId::from_random_bits(7));
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(workspaces.clone()).expect("mounted");
        let server = ControlServer::start(plane, UnixListener::bind(&socket).expect("bound"));
        let control =
            ControlClient::new(ControlClientConfiguration::new(socket)).expect("a client");
        Self {
            machine,
            workspaces,
            client: WorkspacesClient::new(control),
            events,
            _server: server,
            _dir: dir,
        }
    }

    /// The hub of `kp`, at `/git/kp`, with the clone `main` of the platform and what else `machine` has.
    async fn of_kp(machine: Machine) -> Self {
        let origin = RemoteUrl::ssh(&PLATFORM.parse().expect("a repository"));
        held(&machine.disk.worktrees).push(found(
            Path::new("/git/kp/main"),
            &origin,
            &"main".parse().expect("a branch"),
            core::WorktreeKind::Clone,
        ));
        let daemon = Self::on(Arc::new(machine), vec![factory("kp", &[DOCS])]);
        daemon
            .once(|tree| {
                tree.factories
                    .iter()
                    .any(|kp| kp.status == FactoryStatus::Ready)
            })
            .await;
        daemon
    }

    /// The tree once it is what `is_there` looks for, as its live stream says it.
    async fn once(&self, is_there: impl Fn(&Tree) -> bool) -> Tree {
        let mut stream = self.client.follow().await.expect("followed");
        let mut tree = Tree::default();
        let becomes_it = async {
            loop {
                match stream.next().await.expect("the stream goes on") {
                    StreamMessage::Snapshot(snapshot) => tree = snapshot.state,
                    StreamMessage::Change(change) => tree.apply(change.change),
                    StreamMessage::Resync(snapshot) => tree = snapshot.state,
                }
                if is_there(&tree) {
                    return;
                }
            }
        };
        let in_time = tokio::time::timeout(LONG_ENOUGH, becomes_it).await;
        assert!(in_time.is_ok(), "the tree is something else: {tree:?}");
        tree
    }

    async fn start(&self, repository: &str) -> Result<Workspace, StartWorkspaceError> {
        self.client
            .start_workspace(StartWorkspace {
                factory: "kp".parse().expect("a factory name"),
                folders: vec!["0.19".parse().expect("a folder name")],
                prompt: "fix inbox".into(),
                name: None,
                repositories: vec![repository.parse().expect("a repository")],
                base: None,
                parent: None,
                placement: Placement::Anywhere,
                first_session: None,
            })
            .await
            .expect("answered")
    }
}

/// The factory `name`, in the directory of its name below `/git`, on the repositories `named`.
fn factory(name: &str, named: &[&str]) -> HubFactory {
    HubFactory {
        name: name.parse().expect("a factory name"),
        aliases: BTreeSet::new(),
        directory: Some(Path::new("/git").join(name)),
        repositories: named
            .iter()
            .map(|text| text.parse().expect("a repository"))
            .collect(),
        default_repositories: BTreeSet::new(),
    }
}

/// The workspaces in the folder `0.19` of `kp`.
fn in_0_19(tree: &Tree) -> &[Workspace] {
    tree.factories
        .iter()
        .find(|factory| factory.name.as_str() == "kp")
        .and_then(|kp| kp.contents.folders.first())
        .map_or(&[], |folder| &folder.contents.workspaces)
}

/// `kp/0.19/authz` on the platform, whose worktree was being made when its daemon ended.
fn cut_off() -> core::Workspace {
    core::Workspace {
        metadata: core::Workspace::with_worktrees(),
        address: "kp/0.19/authz".parse().expect("an address"),
        machine: "laptop".parse().expect("a machine name"),
        directory: WorkspaceDir::new(Path::new("0.19/authz")).expect("a directory"),
        title: "authz".into(),
        prompt: Some("authz".into()),
        placement: core::Placement::Anywhere,
        parent: None,
        first_session: None,
        repositories: vec![core::WorkspaceRepository {
            repository: PLATFORM.parse().expect("a repository"),
            branches: vec!["feat/authz".parse().expect("a branch")],
            base: None,
        }],
        archived_at: None,
        unfinished: Some(core::Unfinished::Making),
    }
}

#[tokio::test]
async fn a_discovered_worktree_is_adopted_and_followers_hear_of_it() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let mut stream = daemon.client.follow().await.expect("followed");
    let Ok(StreamMessage::Snapshot(snapshot)) = stream.next().await else {
        panic!("no snapshot");
    };
    let mut followed = snapshot.state;

    let discovered = followed.factories[0].contents.discovered.clone();
    let adopted = daemon
        .client
        .adopt_worktree(AdoptWorktree {
            path: discovered[0].worktree.path.clone(),
            name: None,
        })
        .await
        .expect("answered")
        .expect("adopted");
    let Ok(StreamMessage::Change(change)) = stream.next().await else {
        panic!("no change");
    };
    followed.apply(change.change);

    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].worktree.kind, WorktreeKind::Clone);
    assert_eq!(discovered[0].proposed.as_ref(), Some(&adopted.address));
    assert_eq!(
        adopted.directory.as_deref(),
        Some(Path::new("/git/kp/main"))
    );
    assert_eq!(followed.factories[0].contents.workspaces, [adopted]);
    assert_eq!(followed.factories[0].contents.discovered, []);
    assert_eq!(followed, daemon.client.tree().await.expect("the tree"));
}

#[tokio::test]
async fn a_workspace_is_started_archived_and_removed_and_its_events_are_said() {
    let mut daemon = Daemon::of_kp(Machine::default()).await;

    let started = daemon.start(PLATFORM).await.expect("started");
    let workspace = started.address.clone();
    let path = started.directory.clone().expect("a directory");
    held(&daemon.machine.disk.uncommitted).insert(path.clone(), 2);
    let refused = daemon
        .client
        .archive_workspace(ArchiveWorkspace {
            workspace: workspace.clone(),
            if_work_is_lost: IfWorkIsLost::Refuse,
        })
        .await
        .expect("answered");
    let archived = daemon
        .client
        .archive_workspace(ArchiveWorkspace {
            workspace: workspace.clone(),
            if_work_is_lost: IfWorkIsLost::LoseIt,
        })
        .await
        .expect("answered")
        .expect("archived");
    let listed = in_0_19(&daemon.client.tree().await.expect("the tree")).to_vec();
    let removed = daemon
        .client
        .remove_workspace(RemoveWorkspace {
            workspace: workspace.clone(),
            if_work_is_lost: IfWorkIsLost::Refuse,
        })
        .await
        .expect("answered");
    let after = daemon.client.tree().await.expect("the tree");

    assert_eq!(started.worktrees.len(), 1);
    assert_eq!(started.unfinished, None);
    assert_eq!(
        refused,
        Err(EndWorkspaceError::WorkWouldBeLost {
            workspace: workspace.clone(),
            worktrees: vec![WorkToLose {
                path,
                uncommitted: 2,
                unpushed: 0,
                holds: None,
            }],
        })
    );
    assert!(archived.archived_at.is_some());
    assert_eq!(archived.worktrees, []);
    assert_eq!(listed, [archived]);
    assert!(removed.is_ok(), "{removed:?}");
    assert_eq!(in_0_19(&after), []);
    let mut said = Vec::new();
    while said.len() < 4 {
        match daemon.events.next().await.expect("an event") {
            WorkspacesEvent::TreeStated { .. } => {}
            other => said.push(other),
        }
    }
    assert!(
        matches!(
            said.as_slice(),
            [
                WorkspacesEvent::WorkspacePlaced { .. },
                WorkspacesEvent::WorkspaceMade { .. },
                WorkspacesEvent::WorkspaceArchived { .. },
                WorkspacesEvent::WorkspaceRemoved { .. },
            ]
        ),
        "{said:?}"
    );
}

#[tokio::test]
async fn a_clone_that_takes_long_holds_up_nobody_else() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let cloning = daemon.machine.disk.cloning.lock().await;

    let (on_the_docs, on_the_platform) = tokio::join!(daemon.start(DOCS), async {
        daemon.machine.disk.clone_asked.notified().await;
        let started = daemon.start(PLATFORM).await;
        drop(cloning);
        started
    });

    let on_the_platform = on_the_platform.expect("started while the other waits");
    let on_the_docs = on_the_docs.expect("started once the clone was there");
    assert_ne!(on_the_docs.address, on_the_platform.address);
    let tree = daemon.client.tree().await.expect("the tree");
    assert_eq!(in_0_19(&tree).len(), 2);
}

#[tokio::test]
async fn a_worktree_that_is_made_during_a_search_stays_in_the_tree() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let disk = &daemon.machine.disk;
    // The search that the daemon started with.
    disk.looked.notified().await;
    let searching = disk.searching.lock().await;

    // The search looks in `kp` first, and has done so before the worktree is made.
    daemon.workspaces.state_factory(factory("robin", &[]));
    disk.looked.notified().await;
    let started = daemon.start(PLATFORM).await.expect("started");
    drop(searching);
    let tree = daemon
        .once(|tree| tree.factories[1].status == FactoryStatus::Ready)
        .await;

    assert_eq!(in_0_19(&tree), [started]);
}

#[tokio::test]
async fn what_was_cut_off_is_finished_by_the_daemon_that_starts() {
    let machine = Machine::default();
    let kept = machine.stores.workspaces().save(&cut_off()).await;

    let daemon = Daemon::of_kp(machine).await;
    let tree = daemon
        .once(|tree| in_0_19(tree).iter().any(|it| it.unfinished.is_none()))
        .await;

    assert_eq!(kept, Ok(()));
    assert_eq!(in_0_19(&tree)[0].worktrees.len(), 1);
}

#[tokio::test]
async fn what_cannot_be_finished_says_why_and_is_tried_once() {
    let machine = Machine::default();
    let kept = machine.stores.workspaces().save(&cut_off()).await;
    *held(&machine.disk.is_full) = Some("the disk is full".into());

    let daemon = Daemon::of_kp(machine).await;
    let reason = |workspace: &Workspace| workspace.unfinished.clone()?.reason;
    let tree = daemon
        .once(|tree| in_0_19(tree).iter().any(|it| reason(it).is_some()))
        .await;
    // Whatever else happens does not have it tried again.
    daemon.workspaces.state_factory(factory("gmq", &[]));
    daemon
        .once(|tree| {
            tree.factories
                .iter()
                .all(|it| it.status == FactoryStatus::Ready)
                && tree.factories.len() == 2
        })
        .await;

    assert_eq!(kept, Ok(()));
    let unfinished = in_0_19(&tree)[0].unfinished.clone().expect("unfinished");
    assert_eq!(unfinished.work, UnfinishedWork::Making);
    assert!(
        reason(&in_0_19(&tree)[0]).is_some_and(|it| it.contains("the disk is full")),
        "{unfinished:?}"
    );
    assert_eq!(*held(&daemon.machine.disk.tries), 1);
}

#[tokio::test]
async fn a_factory_that_is_gone_leaves_the_tree_and_keeps_its_workspaces() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let started = daemon.start(PLATFORM).await.expect("started");

    daemon
        .workspaces
        .factory_gone("kp".parse().expect("a factory name"));
    daemon.once(|tree| tree.factories.is_empty()).await;
    daemon.workspaces.state_factory(factory("kp", &[DOCS]));
    let again = daemon
        .once(|tree| {
            tree.factories
                .iter()
                .any(|kp| kp.status == FactoryStatus::Ready)
        })
        .await;

    assert_eq!(in_0_19(&again), [started]);
}
