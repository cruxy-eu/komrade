//! The workspaces on a control server of their own, spoken to through their client, as the CLI does.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use komrade_control_api::{RunId, StreamMessage};
use komrade_control_client::{
    ControlClient, ControlClientConfiguration, SendError, SubjectStreamError,
};
use komrade_control_server::{
    ControlPlane, ControlServer, ControlServerConfiguration, FeatureServer,
};
use komrade_kernel::{
    AskedBy, BranchName, ItemNumber, MachineName, RemoteUrl, Repository, SessionId,
    WorkspaceAddress,
};
use komrade_workspaces::{
    self as core, BranchNaming, BuildDirectoriesError, Checkouts, CloneToRemove, EnrollError,
    FoundCheckouts, FoundWorktree, HubProject, LeftBehind, MadeWorktree, MakeCloneError,
    MakeWorktreeError, MemoryCheckouts, MemoryWorkspaceStores, Merges, Occupants, Premises,
    ReadOccupantsError, ReadTakenError, ReadWorktreeError, RemoveWorktreeError, TakeBackError,
    Taken, VacateError, WorkAt, WorkspaceDir, WorkspaceStore, WorkspaceStores, WorkspacesEvent,
    WorktreeToMake,
};
use komrade_workspaces_client::{
    AdoptWorktree, AdoptWorktreeError, ArchiveWorkspace, AskForge, BuildDirectoriesIn,
    BuildDirectoriesStream, BuildSizes, ChangeLayoutError, CleanBuildDirectories,
    CleanBuildDirectoriesError, Consent, EndWorkspaceError, FileList, FilesIn, ForgetWorkspace,
    LayoutList, MergedAt, MergedWorktree, PaneId, PaneTab, PaneTree, PlaceTab, Placement,
    ProjectStatus, Proposal, ProposeWorkspace, RemoveClone, RemoveWorkspace, RemoveWorktree,
    RenameWorkspace, SessionThere, ShareSplit, SplitId, StartWorkspace, StartWorkspaceError,
    TabPlace, ToGiveUp, Tree, TreeSearch, UnfinishedEnd, UnfinishedWork, Way, WorkToLose,
    Workspace, WorkspacesClient, WorktreeFilesStream, WorktreeKind,
};
use komrade_workspaces_conformance::{a_workspace, changed};
use komrade_workspaces_server::{
    StatedProjects, WorkspacesContext, WorkspacesEvents, WorkspacesServer,
};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::sync::Notify;

const PLATFORM: &str = "github.com/acme/platform";
const DOCS: &str = "github.com/acme/docs";

/// After this a test fails, instead of waiting for good.
const LONG_ENOUGH: Duration = Duration::from_secs(10);

/// The worktrees of a machine, in memory, where a test says how long a clone and a search take.
#[derive(Default)]
struct Disk {
    checkouts: MemoryCheckouts,
    /// The directories that were to be removed when nothing is left in them.
    left_empty: Mutex<Vec<PathBuf>>,
    /// Why no worktree can be made, when none can.
    is_full: Mutex<Option<String>>,
    /// Whether a search panics.
    is_broken: AtomicBool,
    /// Where nothing is found, and it is not known whether something is.
    unseen: Mutex<BTreeSet<PathBuf>>,
    /// How often a worktree was asked for.
    tries: Mutex<usize>,
    /// How often build directories were measured.
    measured: Mutex<usize>,
    /// How often the files of a worktree were read anew.
    indexes_opened: Mutex<usize>,
    /// Says that a clone was asked for.
    clone_asked: Notify,
    /// Says that a search looked in a directory.
    looked: Notify,
    /// The build directories that hold a repository.
    with_a_repository: Mutex<BTreeSet<PathBuf>>,
    /// What cannot be deleted of a clone.
    left_behind: Mutex<Option<LeftBehind>>,
    /// Whoever holds it holds up each clone.
    cloning: tokio::sync::Mutex<()>,
    /// Whoever holds it holds up each search, once that looked.
    searching: tokio::sync::Mutex<()>,
}

fn held<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state.lock().expect("no test panicked with it")
}

/// The worktree of the platform at `path`, on `branch`.
fn of_the_platform(path: &str, branch: &str, kind: core::WorktreeKind) -> FoundWorktree {
    FoundWorktree {
        path: path.into(),
        origin: Some(RemoteUrl::ssh(&PLATFORM.parse().expect("a repository"))),
        branch: Some(branch.parse().expect("a branch")),
        kind,
    }
}

impl Checkouts for Disk {
    type Index = core::MemoryIndex;

    async fn index(&self, path: &Path) -> Result<core::MemoryIndex, core::TrackedFilesError> {
        *held(&self.indexes_opened) += 1;
        self.checkouts.index(path).await
    }

    async fn find(&self, directory: &Path, projects: &[PathBuf]) -> FoundCheckouts {
        assert!(
            !self.is_broken.load(Ordering::SeqCst),
            "a search panics in this test"
        );
        let found = self.checkouts.find(directory, projects).await;
        self.looked.notify_one();
        let _until_let_go = self.searching.lock().await;
        found
    }

    async fn taken(
        &self,
        clones: &[PathBuf],
        folder: &Path,
        compare: &BTreeSet<BranchName>,
    ) -> Result<Taken, ReadTakenError> {
        self.checkouts.taken(clones, folder, compare).await
    }

    async fn make_clone(
        &self,
        url: &RemoteUrl,
        path: &Path,
    ) -> Result<Option<BranchName>, MakeCloneError> {
        self.clone_asked.notify_one();
        let _until_let_go = self.cloning.lock().await;
        self.checkouts.make_clone(url, path).await
    }

    async fn fetch_branch(
        &self,
        clone: &Path,
        branch: &BranchName,
    ) -> Result<(), core::FetchBranchError> {
        self.checkouts.fetch_branch(clone, branch).await
    }

    async fn take_back(
        &self,
        worktree: &WorktreeToMake,
        made: &MadeWorktree,
        within: &Path,
    ) -> Result<(), TakeBackError> {
        self.checkouts.take_back(worktree, made, within).await
    }

    async fn make(&self, worktree: &WorktreeToMake) -> Result<MadeWorktree, MakeWorktreeError> {
        *held(&self.tries) += 1;
        if let Some(reason) = held(&self.is_full).clone() {
            let path = worktree.path.clone();
            return Err(MakeWorktreeError::NotMade { path, reason });
        }
        self.checkouts.make(worktree).await
    }

    async fn work_in(
        &self,
        path: &Path,
        root: &Path,
        places: &BTreeMap<PathBuf, WorkspaceAddress>,
    ) -> Result<WorkAt, ReadWorktreeError> {
        if held(&self.unseen).contains(path) {
            let (path, reason) = (path.into(), "its disk may be missing".into());
            return Err(ReadWorktreeError::NothingFound { path, reason });
        }
        self.checkouts.work_in(path, root, places).await
    }

    async fn remove(
        &self,
        worktree: &core::WorktreeToRemove,
        root: &Path,
    ) -> Result<(), RemoveWorktreeError> {
        if held(&self.unseen).contains(&worktree.path) {
            let (path, reason) = (worktree.path.clone(), "its disk may be missing".into());
            return Err(RemoveWorktreeError::NothingFound { path, reason });
        }
        self.checkouts.remove(worktree, root).await
    }

    async fn work_in_clone(
        &self,
        path: &Path,
        within: &Path,
        places: &BTreeMap<PathBuf, WorkspaceAddress>,
    ) -> Result<WorkAt, ReadWorktreeError> {
        self.checkouts.work_in_clone(path, within, places).await
    }

    async fn remove_clone(
        &self,
        clone: &CloneToRemove,
        within: &Path,
    ) -> Result<Option<LeftBehind>, RemoveWorktreeError> {
        let removed = self.checkouts.remove_clone(clone, within).await;
        removed.map(|_| held(&self.left_behind).clone())
    }

    async fn resolve(&self, paths: &BTreeSet<PathBuf>) -> BTreeMap<PathBuf, PathBuf> {
        self.checkouts.resolve(paths).await
    }

    async fn measure_build_directories(
        &self,
        path: &Path,
    ) -> Result<Vec<core::BuildDirectory>, BuildDirectoriesError> {
        *held(&self.measured) += 1;
        self.checkouts.measure_build_directories(path).await
    }

    async fn clean_build_directories(
        &self,
        path: &Path,
    ) -> Result<core::Cleaned, BuildDirectoriesError> {
        let mut cleaned = self.checkouts.clean_build_directories(path).await?;
        cleaned.kept = held(&self.with_a_repository).clone();
        Ok(cleaned)
    }

    async fn remove_if_empty(&self, directory: &Path) -> Option<LeftBehind> {
        held(&self.left_empty).push(directory.into());
        self.checkouts.remove_if_empty(directory).await
    }

    async fn is_there(&self, path: &Path) -> bool {
        self.checkouts.is_there(path).await
    }
}

/// What outlives a daemon: what it kept, and the worktrees of its machine.
#[derive(Default)]
struct Machine {
    stores: MemoryWorkspaceStores,
    disk: Disk,
    /// The worktrees in no project.
    outside: core::MemoryOutside,
    /// Each workspace that was to be vacated, with the worktrees that were there then.
    vacated: Mutex<Vec<(WorkspaceAddress, Vec<PathBuf>)>>,
    /// Who asked for the last of those, when they said where they are.
    caller: Mutex<Option<core::Caller>>,
    /// Each workspace that was adopted, with its directory.
    enrolled: Mutex<Vec<(WorkspaceAddress, PathBuf)>>,
    /// Why what runs in a workspace does not join it or end, when it does not.
    stays: Mutex<Option<String>>,
    /// What runs in each workspace, by its name, with what its agent does.
    sessions: Mutex<BTreeMap<String, core::AgentIs>>,
    /// Those of them whose agent begins to work once somebody read what runs there.
    begin_once_read: Mutex<Vec<String>>,
    /// Whoever holds it holds up the end of what runs in a workspace.
    ending: tokio::sync::Mutex<()>,
    /// What runs in no workspace, by the directory it is in.
    others: Mutex<BTreeMap<PathBuf, String>>,
    /// What its forge says of each branch.
    forge: Mutex<BTreeMap<String, core::MergedAt>>,
    /// Each branch that its forge was asked about.
    asked: Mutex<Vec<core::BranchAt>>,
    /// Whoever holds it holds up what its forge says of a number.
    looking_up: tokio::sync::Mutex<()>,
    look_up_asked: tokio::sync::Notify,
    /// The words that its forge was asked to look for in titles, and how.
    searched: Mutex<Vec<(String, core::AskForge)>>,
    /// How long that may take, when not as long as it may in any daemon.
    occupants_within: Mutex<Option<Duration>>,
    /// How often it was looked for what is in no project.
    looked_outside: Mutex<usize>,
    /// How often its daemon looks for what is in no project, while the tree is followed.
    search_outside_every: Option<Duration>,
    /// How often its daemon searches, when not as often as any does.
    search_every: Option<Duration>,
}

struct Parts(Arc<Machine>);

/// What runs in the workspaces of a machine: nothing, what it is told, or what does not end.
struct Running(Arc<Machine>);

impl Occupants for Running {
    async fn enroll(
        &self,
        workspace: &WorkspaceAddress,
        directory: &Path,
    ) -> Result<(), EnrollError> {
        held(&self.0.enrolled).push((workspace.clone(), directory.into()));
        match held(&self.0.stays).clone() {
            Some(reason) => Err(EnrollError { reason }),
            None => Ok(()),
        }
    }

    async fn vacate(
        &self,
        _: &AskedBy,
        workspace: &WorkspaceAddress,
        premises: &Premises,
        may_end: &core::MayEnd,
        caller: Option<&core::Caller>,
    ) -> Result<(), VacateError> {
        *held(&self.0.caller) = caller.cloned();
        let _ending = self.0.ending.lock().await;
        let mut worktrees = Vec::new();
        if let Some(directory) = &premises.directory {
            let found = self.0.disk.checkouts.find(directory, &[]).await;
            worktrees.extend(found.worktrees.into_iter().map(|found| found.path));
        }
        held(&self.0.vacated).push((workspace.clone(), worktrees));
        let mut sessions = held(&self.0.sessions);
        let working = sessions
            .iter()
            .filter(|(name, agent)| match may_end {
                core::MayEnd::UnlessItWorks { agreed } => {
                    **agent == core::AgentIs::Working && !agreed.contains(&name.as_str().into())
                }
                core::MayEnd::NothingNew => true,
            })
            .map(|(name, _)| occupant(name));
        let working: BTreeSet<_> = working.collect();
        if !working.is_empty() {
            return Err(VacateError::HeldBack { working });
        }
        match held(&self.0.stays).clone() {
            Some(reason) => Err(VacateError::NotAllEnded { reason }),
            None => {
                sessions.clear();
                Ok(())
            }
        }
    }

    async fn of_workspace(
        &self,
        _: &WorkspaceAddress,
        _: &Premises,
    ) -> Result<BTreeMap<core::Occupant, core::AgentIs>, ReadOccupantsError> {
        let mut sessions = held(&self.0.sessions);
        let read = sessions
            .iter()
            .map(|(name, agent)| (occupant(name), *agent));
        let read = read.collect();
        for name in held(&self.0.begin_once_read).drain(..) {
            sessions.insert(name, core::AgentIs::Working);
        }
        Ok(read)
    }

    async fn within(
        &self,
        directory: &Path,
    ) -> Result<BTreeSet<core::Occupant>, ReadOccupantsError> {
        let others = held(&self.0.others);
        let inside = others
            .iter()
            .filter(|(path, _)| path.starts_with(directory));
        Ok(inside.map(|(_, name)| occupant(name)).collect())
    }

    async fn end(
        &self,
        _: &AskedBy,
        _: &Path,
        named: &BTreeSet<SessionId>,
    ) -> Result<(), core::EndOccupantsError> {
        held(&self.0.others).retain(|_, name| !named.contains(&name.as_str().into()));
        Ok(())
    }
}

fn occupant(name: &str) -> core::Occupant {
    core::Occupant {
        id: name.into(),
        name: name.to_owned(),
    }
}

/// The forge of a machine, which says nothing of a branch that it was told nothing of.
struct Forge(Arc<Machine>);

impl Merges for Forge {
    async fn merged_at(&self, branch: &core::BranchAt) -> core::MergedAt {
        held(&self.0.asked).push(branch.clone());
        let told = held(&self.0.forge).get(branch.branch.as_str()).cloned();
        match told {
            Some(merged) => merged,
            None => std::future::pending().await,
        }
    }
}

impl core::ForgeItems for Forge {
    async fn look_up(
        &self,
        number: ItemNumber,
        repositories: &BTreeSet<Repository>,
        _: core::AskForge,
    ) -> BTreeMap<Repository, core::LookedUp> {
        self.0.look_up_asked.notify_one();
        let _answers = self.0.looking_up.lock().await;
        let in_one = |repository: &Repository| {
            let item = core::ForgeItem {
                repository: repository.clone(),
                number,
                title: "fix: retry the failed uploads".into(),
                author: "ada".into(),
                kind: core::ItemKind::Issue {
                    state: core::IssueState::Open,
                },
                as_of: None,
            };
            (repository.clone(), core::LookedUp::Found(item))
        };
        repositories.iter().map(in_one).collect()
    }

    async fn titles(
        &self,
        words: &core::TitleWords,
        _: &BTreeSet<Repository>,
        ask: core::AskForge,
    ) -> core::FoundTitles {
        held(&self.0.searched).push((words.to_string(), ask));
        core::FoundTitles::default()
    }
}

/// What is in no project of a machine.
struct Outside(Arc<Machine>);

impl core::OutsideProjects for Outside {
    async fn find(&self) -> Result<Vec<core::OutsideWorktree>, core::FindOutsideError> {
        *held(&self.0.looked_outside) += 1;
        self.0.outside.find().await
    }
}

impl WorkspacesContext for Parts {
    type Stores = MemoryWorkspaceStores;
    type Checkouts = Disk;

    fn stores(&self) -> &MemoryWorkspaceStores {
        &self.0.stores
    }

    fn checkouts(&self) -> &Disk {
        &self.0.disk
    }

    fn branch_naming(&self) -> BranchNaming {
        BranchNaming::default()
    }

    fn search_outside_every(&self) -> Duration {
        let every = self.0.search_outside_every;
        every.unwrap_or(Duration::from_hours(1))
    }

    fn search_every(&self) -> Duration {
        // No test takes an hour: only one that says how often sees a search come due.
        self.0.search_every.unwrap_or(Duration::from_hours(1))
    }

    fn occupants_within(&self) -> Duration {
        held(&self.0.occupants_within).unwrap_or(LONG_ENOUGH)
    }

    fn merges_within(&self) -> Duration {
        Duration::from_millis(20)
    }
}

/// `projects`, in a fleet with no other hub.
fn of_this_hub(projects: Vec<HubProject>) -> StatedProjects {
    StatedProjects {
        projects,
        ..StatedProjects::default()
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
    fn on(machine: Arc<Machine>, projects: Vec<HubProject>) -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        let socket = dir.path().join("daemon.sock");
        let parts = Parts(Arc::clone(&machine));
        let running = Running(Arc::clone(&machine));
        let forge = Forge(Arc::clone(&machine));
        let outside = Outside(Arc::clone(&machine));
        let run = RunId::from_random_bits(7);
        let (workspaces, events) = WorkspacesServer::start(
            parts,
            running,
            forge,
            outside,
            laptop(),
            of_this_hub(projects),
            run,
        );
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(workspaces.clone()).expect("mounted");
        plane.mount_subject(workspaces.clone()).expect("mounted");
        plane.mount_subject(workspaces.files()).expect("mounted");
        plane.mount_subject(workspaces.layouts()).expect("mounted");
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
        machine.disk.checkouts.put(of_the_platform(
            "/git/kp/main",
            "main",
            core::WorktreeKind::Clone,
        ));
        let daemon = Self::on(Arc::new(machine), vec![project("kp", &[DOCS])]);
        daemon
            .once(|tree| {
                tree.projects
                    .iter()
                    .any(|kp| kp.status == ProjectStatus::Ready)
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

    async fn adopt(&self, path: &str) -> Result<Workspace, AdoptWorktreeError> {
        self.client
            .adopt_worktree(AdoptWorktree {
                path: path.into(),
                name: None,
            })
            .await
            .expect("answered")
    }

    async fn start(&self, repository: &str) -> Result<Workspace, StartWorkspaceError> {
        self.client
            .start_workspace(fix_inbox(repository))
            .await
            .expect("answered")
    }
}

/// Starting `kp/0.19/fix-inbox` on `repository`.
fn fix_inbox(repository: &str) -> StartWorkspace {
    StartWorkspace {
        project: "kp".parse().expect("a project name"),
        folders: vec!["0.19".parse().expect("a folder name")],
        prompt: "fix inbox".into(),
        name: None,
        branch: None,
        repositories: vec![repository.parse().expect("a repository")],
        base: None,
        parent: None,
        placement: Placement::Anywhere,
    }
}

fn laptop() -> MachineName {
    "laptop".parse().expect("a machine name")
}

/// The project `name`, in the directory of its name below `/git`, on the repositories `named`.
fn project(name: &str, named: &[&str]) -> HubProject {
    HubProject {
        codes: BTreeMap::new(),
        name: name.parse().expect("a project name"),
        aliases: BTreeSet::new(),
        directory: Some(Path::new("/git").join(name)),
        repositories: named
            .iter()
            .map(|text| text.parse().expect("a repository"))
            .collect(),
        default_repositories: BTreeSet::new(),
    }
}

/// A worktree of the platform that somebody made with git.
fn by_hand() -> FoundWorktree {
    of_the_platform("/git/kp/by-hand", "by-hand", core::WorktreeKind::Linked)
}

/// The workspaces in the folder `0.19` of `kp`.
fn in_0_19(tree: &Tree) -> &[Workspace] {
    tree.projects
        .iter()
        .find(|project| project.name.as_str() == "kp")
        .and_then(|kp| kp.contents.folders.first())
        .map_or(&[], |folder| &folder.contents.workspaces)
}

/// `kp/0.19/authz` on the platform, whose worktree was being made when its daemon ended.
fn cut_off() -> core::Workspace {
    a_workspace("kp/0.19/authz", |it| {
        it.prompt = Some("authz".into());
        it.repositories = vec![core::WorkspaceRepository {
            repository: PLATFORM.parse().expect("a repository"),
            branches: vec!["feat/authz".parse().expect("a branch")],
            base: None,
        }];
        it.unfinished = Some(core::Unfinished::Making);
    })
}

#[tokio::test]
async fn a_discovered_worktree_is_adopted_and_followers_hear_of_it() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let mut stream = daemon.client.follow().await.expect("followed");
    let Ok(StreamMessage::Snapshot(snapshot)) = stream.next().await else {
        panic!("no snapshot");
    };
    let mut followed = snapshot.state;

    let discovered = followed.projects[0].contents.discovered.clone();
    let adopted = daemon
        .client
        .adopt_worktree(AdoptWorktree {
            path: discovered[0].worktree.path.clone(),
            name: None,
        })
        .await
        .expect("answered")
        .expect("adopted");
    let hears_all = async {
        while followed.projects[0].contents.workspaces.is_empty()
            || followed.search != TreeSearch::Done
        {
            let Ok(StreamMessage::Change(change)) = stream.next().await else {
                panic!("no change");
            };
            followed.apply(change.change);
        }
    };
    let heard = tokio::time::timeout(LONG_ENOUGH, hears_all).await;
    heard.expect("followers hear of it, and of the end of the search");

    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].worktree.kind, WorktreeKind::Clone);
    assert_eq!(discovered[0].proposed.as_ref(), Some(&adopted.address));
    assert_eq!(
        adopted.directory.as_deref(),
        Some(Path::new("/git/kp/main"))
    );
    assert_eq!(followed.projects[0].contents.workspaces, [adopted]);
    assert_eq!(followed.projects[0].contents.discovered, []);
    assert_eq!(followed, daemon.client.tree().await.expect("the tree"));
}

#[tokio::test]
async fn the_daemon_starts_a_workspace_for_whoever_asked_and_gets_what_a_client_does() {
    let mut daemon = Daemon::of_kp(Machine::default()).await;
    let asked_by = AskedBy::Session {
        id: SessionId::from("claude"),
        address: None,
    };
    // A name that I set is refused when it is taken.
    let named = || StartWorkspace {
        name: Some("inbox".parse().expect("a name")),
        ..fix_inbox(PLATFORM)
    };
    let start = || {
        let server = &daemon.workspaces;
        server.start_workspace(asked_by.clone(), named())
    };

    let started = start().await.expect("they run").expect("started");
    let refused = start().await.expect("they run").expect_err("refused");

    let tree = daemon.client.tree().await.expect("the tree");
    assert_eq!(in_0_19(&tree), [started]);
    let to_a_client = daemon.client.start_workspace(named()).await;
    assert_eq!(to_a_client.expect("answered"), Err(refused));
    let placed_for = loop {
        if let WorkspacesEvent::WorkspacePlaced { asked_by, .. } =
            daemon.events.next().await.expect("an event")
        {
            break asked_by;
        }
    };
    assert_eq!(placed_for, asked_by);
}

#[tokio::test]
async fn a_workspace_is_started_archived_and_removed_and_its_events_are_said() {
    let mut daemon = Daemon::of_kp(Machine::default()).await;

    let started = daemon.start(PLATFORM).await.expect("started");
    let workspace = started.address.clone();
    let path = started.worktrees[0].path.clone();
    let work = core::WorkToLose {
        uncommitted: 2,
        unpushed: 0,
        only_tagged: 0,
    };
    daemon.machine.disk.checkouts.work_on(&path, work);
    let refused = daemon
        .client
        .archive_workspace(ArchiveWorkspace {
            workspace: workspace.clone(),
            consent: Consent::default(),
            caller: None,
        })
        .await
        .expect("answered");
    let archived = daemon
        .client
        .archive_workspace(ArchiveWorkspace {
            workspace: workspace.clone(),
            consent: Consent {
                lose_work: BTreeSet::from([path.clone()]),
                ..Consent::default()
            },
            caller: None,
        })
        .await
        .expect("answered")
        .expect("archived")
        .workspace;
    let listed = in_0_19(&daemon.client.tree().await.expect("the tree")).to_vec();
    let removed = daemon
        .client
        .remove_workspace(RemoveWorkspace {
            workspace: workspace.clone(),
            consent: Consent::default(),
            caller: None,
        })
        .await
        .expect("answered");
    let after = daemon.client.tree().await.expect("the tree");

    assert_eq!(started.worktrees.len(), 1);
    assert_eq!(started.unfinished, None);
    assert_eq!(
        refused,
        Err(EndWorkspaceError::ConsentNeeded {
            workspace: workspace.clone(),
            unfinished: None,
            to_give_up: Box::new(ToGiveUp {
                work: vec![WorkToLose {
                    path,
                    uncommitted: 2,
                    unpushed: 0,
                    only_tagged: 0,
                    merged: None,
                }],
                ..ToGiveUp::default()
            }),
        })
    );
    assert!(archived.archived_at.is_some());
    assert_eq!(archived.worktrees, []);
    assert_eq!(listed, [archived]);
    assert!(removed.is_ok(), "{removed:?}");
    assert_eq!(in_0_19(&after), []);
    let mut said = Vec::new();
    while said.len() < 3 {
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
                WorkspacesEvent::WorkspaceArchived { .. },
                WorkspacesEvent::WorkspaceRemoved { .. },
            ]
        ),
        "{said:?}"
    );
}

/// `kp/0.19/authz` on the platform and the docs, which nothing was begun of.
fn on_two_repositories() -> core::Workspace {
    changed(cut_off(), |it| {
        it.layout = core::Layout::HoldsWorktrees;
        it.unfinished = None;
        it.repositories.push(core::WorkspaceRepository {
            repository: DOCS.parse().expect("a repository"),
            ..it.repositories[0].clone()
        });
    })
}

fn to_forget(places: &[PathBuf]) -> Consent {
    Consent {
        forget: places.iter().cloned().collect(),
        ..Consent::default()
    }
}

async fn remove(
    daemon: &Daemon,
    consent: Consent,
) -> Result<komrade_workspaces_client::Ended, EndWorkspaceError> {
    let workspace = cut_off().into_parts().address;
    let remove = RemoveWorkspace {
        workspace,
        consent,
        caller: None,
    };
    let answer = daemon.client.remove_workspace(remove).await;
    answer.expect("answered")
}

#[tokio::test]
async fn the_worktrees_go_once_what_runs_there_ended_and_a_refused_end_ends_nothing() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let started = daemon.start(PLATFORM).await.expect("started");
    let (workspace, path) = (started.address, started.worktrees[0].path.clone());
    let checkouts = &daemon.machine.disk.checkouts;
    let work = |uncommitted| core::WorkToLose {
        uncommitted,
        unpushed: 0,
        only_tagged: 0,
    };
    let end = || async {
        let remove = RemoveWorkspace {
            workspace: workspace.clone(),
            consent: Consent::default(),
            caller: None,
        };
        let answer = daemon.client.remove_workspace(remove).await;
        answer.expect("answered")
    };

    checkouts.work_on(&path, work(2));
    let refused = end().await;
    let ended_nothing = held(&daemon.machine.vacated).is_empty();
    checkouts.work_on(&path, work(0));
    *held(&daemon.machine.stays) = Some("tmux did not answer".into());
    let occupied = end().await;
    let left = checkouts.find(&path, &[]).await.worktrees.len();
    *held(&daemon.machine.stays) = None;
    let removed = end().await;

    assert!(
        matches!(refused, Err(EndWorkspaceError::ConsentNeeded { .. })),
        "{refused:?}"
    );
    assert!(ended_nothing);
    assert_eq!(
        occupied,
        Err(EndWorkspaceError::NotEnded {
            workspace: workspace.clone(),
            reason: "tmux did not answer. Asking again goes on with the end, and so does the next start of the daemon, \
                     unless work would be lost or an agent works"
                .into(),
            worktrees: vec![],
        })
    );
    assert_eq!(left, 1);
    assert!(removed.is_ok(), "{removed:?}");
    assert_eq!(checkouts.find(&path, &[]).await.worktrees, []);
    // The worktree was there each time.
    let vacated = (workspace, vec![path]);
    assert_eq!(*held(&daemon.machine.vacated), [vacated.clone(), vacated]);
}

#[tokio::test]
async fn an_agent_that_begins_to_work_at_the_last_moment_keeps_the_workspace_also_from_the_next_daemon()
 {
    for how in [core::End::Archive, core::End::Remove] {
        let daemon = Daemon::of_kp(Machine::default()).await;
        let workspace = daemon.start(PLATFORM).await.expect("started").address;
        let machine = Arc::clone(&daemon.machine);
        held(&machine.sessions).insert("claude".into(), core::AgentIs::NotWorking);
        held(&machine.begin_once_read).push("claude".into());
        let before = daemon.client.tree().await.expect("the tree");
        let mut followed = daemon.client.follow().await.expect("followed");

        let refused = end(&daemon, how, &workspace, Consent::default()).await;
        // Whoever follows heard that it ends, and has to hear that it stays.
        let mut heard = Tree::default();
        let mut was_ending = false;
        let hears_that_it_stays = async {
            while !was_ending || in_0_19(&heard) != in_0_19(&before) {
                match followed.next().await.expect("the stream goes on") {
                    StreamMessage::Change(change) => heard.apply(change.change),
                    StreamMessage::Snapshot(whole) | StreamMessage::Resync(whole) => {
                        heard = whole.state;
                    }
                }
                was_ending |= in_0_19(&heard).iter().any(|it| it.unfinished.is_some());
            }
        };
        let in_time = tokio::time::timeout(LONG_ENOUGH, hears_that_it_stays).await;
        assert!(
            in_time.is_ok(),
            "it still ends for whoever follows: {heard:?}"
        );
        let after = daemon.client.tree().await.expect("the tree");
        // The turn is over by the time that the daemon starts again, and nobody asked for the end since.
        held(&machine.sessions).insert("claude".into(), core::AgentIs::NotWorking);
        drop(daemon);
        let next = Daemon::on(Arc::clone(&machine), vec![project("kp", &[DOCS])]);
        next.once(|tree| {
            let mut projects = tree.projects.iter();
            projects.any(|kp| kp.status == ProjectStatus::Ready)
        })
        .await;
        let restarted = next.client.tree().await.expect("the tree");
        // What a daemon finishes by itself comes before what it is asked for.
        next.start(PLATFORM).await.expect("started");
        let times = held(&machine.vacated).len();
        held(&machine.begin_once_read).push("claude".into());
        let consent = Consent {
            end_sessions: ["claude".into()].into(),
            ..Consent::default()
        };
        let agreed = end(&next, how, &workspace, consent).await;

        let Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) = refused else {
            panic!("it is not refused for the agent: {refused:?}");
        };
        let working: Vec<_> = to_give_up.working.iter().map(|it| &it.terminal).collect();
        assert_eq!(working, ["claude"]);
        assert_eq!(in_0_19(&after), in_0_19(&before));
        assert_eq!(in_0_19(&restarted), in_0_19(&before));
        assert_eq!(times, 1, "the next daemon ends nothing by itself");
        assert_eq!(agreed, Ok(()));
        assert!(held(&machine.sessions).is_empty());
    }
}

/// Archives or removes `workspace`, as a client asks for it.
async fn end(
    daemon: &Daemon,
    how: core::End,
    workspace: &WorkspaceAddress,
    consent: Consent,
) -> Result<(), EndWorkspaceError> {
    let workspace = workspace.clone();
    let caller = None;
    let ended = match how {
        core::End::Archive => {
            let archive = komrade_workspaces_client::ArchiveWorkspace {
                workspace,
                consent,
                caller,
            };
            daemon.client.archive_workspace(archive).await
        }
        core::End::Remove => {
            let remove = RemoveWorkspace {
                workspace,
                consent,
                caller,
            };
            daemon.client.remove_workspace(remove).await
        }
    };
    ended.expect("answered").map(|_| ())
}

#[tokio::test]
async fn what_ends_with_a_workspace_is_told_where_whoever_archives_or_removes_it_is() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let workspace = daemon.start(PLATFORM).await.expect("started").address;
    let in_terminal = |terminal: &str| komrade_workspaces_client::Caller {
        terminal: terminal.into(),
        lobby: komrade_workspaces_client::Lobby {
            command: "komrade session pick".into(),
            directory: "/home/me".into(),
        },
    };
    let told = |terminal: &str| {
        Some(core::Caller {
            terminal: terminal.into(),
            lobby: core::Lobby {
                command: "komrade session pick".into(),
                directory: "/home/me".into(),
            },
        })
    };

    let archive = ArchiveWorkspace {
        workspace: workspace.clone(),
        consent: Consent::default(),
        caller: Some(in_terminal("kp/authz/terminal")),
    };
    let archived = daemon.client.archive_workspace(archive).await;
    let by_archiving = held(&daemon.machine.caller).take();
    let remove = RemoveWorkspace {
        workspace,
        consent: Consent::default(),
        caller: Some(in_terminal("kp/authz/claude")),
    };
    let removed = daemon.client.remove_workspace(remove).await;
    let by_removing = held(&daemon.machine.caller).take();

    assert!(matches!(archived, Ok(Ok(_))), "{archived:?}");
    assert_eq!(by_archiving, told("kp/authz/terminal"));
    assert!(matches!(removed, Ok(Ok(_))), "{removed:?}");
    assert_eq!(by_removing, told("kp/authz/claude"));
}

#[tokio::test]
async fn an_adoption_is_answered_once_what_runs_there_is_part_of_the_workspace_or_says_that_it_is_not()
 {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let checkouts = &daemon.machine.disk.checkouts;
    for name in ["one", "two"] {
        checkouts.put(FoundWorktree {
            path: format!("/git/kp/{name}").into(),
            origin: Some(RemoteUrl::ssh(&DOCS.parse().expect("a repository"))),
            branch: Some(name.parse().expect("a branch")),
            kind: core::WorktreeKind::Linked,
        });
    }

    let adopted = daemon.adopt("/git/kp/one").await.expect("adopted");
    *held(&daemon.machine.stays) = Some("the disk is full".into());
    let refused = daemon.adopt("/git/kp/two").await;
    let listed = daemon.client.tree().await.expect("a tree");

    let two: WorkspaceAddress = "kp/two".parse().expect("an address");
    assert_eq!(
        refused,
        Err(AdoptWorktreeError::SessionsNotKept {
            workspace: two.clone(),
            reason: "the disk is full".into(),
        })
    );
    assert_eq!(
        *held(&daemon.machine.enrolled),
        [
            (adopted.address, PathBuf::from("/git/kp/one")),
            (two.clone(), PathBuf::from("/git/kp/two")),
        ]
    );
    let workspaces = &listed.projects[0].contents.workspaces;
    assert!(workspaces.iter().any(|listed| listed.address == two));
}

#[tokio::test]
async fn a_workspace_whose_sessions_do_not_end_in_time_stays_and_ends_when_i_ask_again() {
    let daemon = Daemon::of_kp(Machine {
        occupants_within: Mutex::new(Some(Duration::from_millis(200))),
        ..Machine::default()
    })
    .await;
    let started = daemon.start(PLATFORM).await.expect("started");
    let (workspace, path) = (started.address, started.directory.expect("a directory"));
    let checkouts = &daemon.machine.disk.checkouts;
    let end = || async {
        let remove = RemoveWorkspace {
            workspace: workspace.clone(),
            consent: Consent::default(),
            caller: None,
        };
        let answer = daemon.client.remove_workspace(remove).await;
        answer.expect("answered")
    };

    let hanging = daemon.machine.ending.lock().await;
    let too_late = end().await;
    let left = checkouts.find(&path, &[]).await.worktrees.len();
    drop(hanging);
    *held(&daemon.machine.occupants_within) = None;
    held(&daemon.machine.sessions).insert("claude".into(), core::AgentIs::Working);
    let held_back = end().await;
    held(&daemon.machine.sessions).clear();
    let removed = end().await;

    assert_eq!(
        too_late,
        Err(EndWorkspaceError::NotEnded {
            workspace: workspace.clone(),
            reason: "what runs there did not end within 200ms. Asking again goes on with the end, and so does the next \
                     start of the daemon, unless work would be lost or an agent works"
                .into(),
            worktrees: vec![],
        })
    );
    assert!(
        matches!(
            held_back,
            Err(EndWorkspaceError::ConsentNeeded {
                unfinished: Some(UnfinishedEnd::Removing),
                ..
            })
        ),
        "{held_back:?}"
    );
    assert_eq!(left, 1);
    assert!(removed.is_ok(), "{removed:?}");
    assert_eq!(checkouts.find(&path, &[]).await.worktrees, []);
}

#[tokio::test]
async fn a_workspace_that_is_not_found_goes_when_i_agree_to_forget_with_the_worktrees_that_are() {
    let above = Path::new("/git/kp/0.19/authz");
    let [unseen, there] = ["platform", "docs"].map(|name| above.join(name));
    let machine = Machine::default();
    let kept = machine
        .stores
        .workspaces()
        .save(&on_two_repositories())
        .await;
    held(&machine.disk.unseen).insert(unseen.clone());
    machine.disk.checkouts.put(FoundWorktree {
        path: there.clone(),
        origin: Some(RemoteUrl::ssh(&DOCS.parse().expect("a repository"))),
        branch: Some("feat/authz".parse().expect("a branch")),
        kind: core::WorktreeKind::Linked,
    });
    let daemon = Daemon::of_kp(machine).await;

    let refused = remove(&daemon, Consent::default()).await;
    let stays = in_0_19(&daemon.client.tree().await.expect("the tree")).len();
    let forgotten = remove(&daemon, to_forget(std::slice::from_ref(&unseen)));
    let forgotten = forgotten.await.expect("removed");
    let after = daemon.client.tree().await.expect("the tree");
    let on_disk = daemon.machine.disk.checkouts.find(&there, &[]).await;

    assert_eq!(kept, Ok(()));
    let error = refused.expect_err("refused");
    assert!(error.to_string().contains("Agree to forget"), "{error}");
    assert!(
        matches!(&error, EndWorkspaceError::ConsentNeeded { to_give_up, .. } if to_give_up.not_found.len() == 1),
        "{error:?}"
    );
    assert_eq!(stays, 1);
    assert_eq!(forgotten.nothing_at, [unseen]);
    assert_eq!(in_0_19(&after), []);
    assert_eq!(on_disk.worktrees, []);
    assert_eq!(*held(&daemon.machine.disk.left_empty), [above]);
}

#[tokio::test]
async fn every_worktree_that_is_not_found_is_said() {
    let places = ["docs", "platform"].map(|name| Path::new("/git/kp/0.19/authz").join(name));
    let machine = Machine::default();
    let kept = machine
        .stores
        .workspaces()
        .save(&on_two_repositories())
        .await;
    held(&machine.disk.unseen).extend(places.clone());
    let daemon = Daemon::of_kp(machine).await;

    let refused = remove(&daemon, Consent::default()).await;
    let ended = remove(&daemon, to_forget(&places)).await.expect("removed");

    assert_eq!(kept, Ok(()));
    let Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) = refused else {
        panic!("not refused: {refused:?}");
    };
    assert_eq!(to_give_up.not_found.len(), 2);
    assert_eq!(ended.nothing_at, places);
}

#[tokio::test]
async fn work_that_is_there_again_survives_the_consent_to_forget_it() {
    let path = PathBuf::from("/git/kp/0.19/authz");
    let workspace = changed(cut_off(), |it| it.unfinished = None);
    let machine = Machine::default();
    let kept = machine.stores.workspaces().save(&workspace).await;
    machine.disk.checkouts.put(of_the_platform(
        "/git/kp/0.19/authz",
        "feat/authz",
        core::WorktreeKind::Linked,
    ));
    let work = core::WorkToLose {
        uncommitted: 2,
        unpushed: 0,
        only_tagged: 0,
    };
    machine.disk.checkouts.work_on(&path, work);
    held(&machine.disk.unseen).insert(path.clone());
    let daemon = Daemon::of_kp(machine).await;

    let not_found = remove(&daemon, Consent::default()).await;
    held(&daemon.machine.disk.unseen).clear();
    let refused = remove(&daemon, to_forget(std::slice::from_ref(&path))).await;
    let on_disk = daemon.machine.disk.checkouts.find(&path, &[]).await;

    assert_eq!(kept, Ok(()));
    assert!(
        matches!(&not_found, Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) if to_give_up.not_found.len() == 1),
        "{not_found:?}"
    );
    assert!(
        matches!(&refused, Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) if to_give_up.work.len() == 1),
        "{refused:?}"
    );
    assert_eq!(on_disk.worktrees.len(), 1);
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

fn thinking_of(input: &str) -> ProposeWorkspace {
    ProposeWorkspace {
        project: "kp".parse().expect("a project name"),
        folders: vec![],
        input: input.into(),
        name: None,
        branch: None,
        repositories: vec![],
        base: None,
        ask: AskForge::IfOn,
    }
}

#[tokio::test]
async fn a_forge_that_is_slow_with_a_number_holds_up_no_name_that_i_type_after_it() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let slow = daemon.machine.looking_up.lock().await;

    let number = daemon.client.propose_workspace(thinking_of("#88"));
    let (number, name) = tokio::join!(number, async {
        daemon.machine.look_up_asked.notified().await;
        let name = daemon.client.propose_workspace(thinking_of("login"));
        let name = tokio::time::timeout(Duration::from_secs(5), name).await;
        drop(slow);
        name
    });

    let name = name.expect("while the forge is silent").expect("answered");
    let name = name.expect("proposed").proposals;
    assert!(
        matches!(name.as_slice(), [Proposal::New { .. }, ..]),
        "{name:?}"
    );
    number.expect("answered").expect("proposed");
}

#[tokio::test]
async fn words_are_looked_for_in_titles_as_whoever_asks_says() {
    let daemon = Daemon::of_kp(Machine::default()).await;

    for ask in [AskForge::Known, AskForge::IfOn] {
        let asked = ProposeWorkspace {
            ask,
            ..thinking_of("Failed uploads")
        };
        let proposed = daemon.client.propose_workspace(asked).await;
        let proposed = proposed.expect("answered").expect("proposed").proposals;
        assert!(
            matches!(proposed.as_slice(), [Proposal::New { .. }]),
            "{proposed:?}"
        );
    }

    let words = || "failed uploads".to_owned();
    assert_eq!(
        *held(&daemon.machine.searched),
        [
            (words(), core::AskForge::Known),
            (words(), core::AskForge::IfOn)
        ]
    );
}

#[tokio::test]
async fn a_number_is_looked_up_and_answered_with_what_it_is_and_what_it_would_make() {
    let daemon = Daemon::of_kp(Machine::default()).await;

    let proposed = daemon.client.propose_workspace(thinking_of("#88"));
    let proposed = proposed.await.expect("answered").expect("proposed");

    let proposed = proposed.proposals.first().expect("one at least");
    let Proposal::OfItem { item, makes } = proposed else {
        panic!("of no item: {proposed:?}");
    };
    assert_eq!(item.title, "fix: retry the failed uploads");
    assert_eq!(item.number.get(), 88);
    let Proposal::New {
        workspace, branch, ..
    } = &**makes
    else {
        panic!("nothing new: {makes:?}");
    };
    assert_eq!(workspace.to_string(), "kp/retry-failed-uploads");
    assert_eq!(branch.as_str(), "88-retry-failed-uploads");
}

#[tokio::test]
async fn a_worktree_that_is_made_during_a_search_stays_in_the_tree() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let disk = &daemon.machine.disk;
    // The search that the daemon started with.
    disk.looked.notified().await;
    let searching = disk.searching.lock().await;
    disk.checkouts.put(by_hand());

    // Adopting what is not known searches, which has looked before the worktree is made.
    let (adopted, started) = tokio::join!(daemon.adopt("/git/kp/by-hand"), async {
        disk.looked.notified().await;
        let started = daemon.start(PLATFORM).await;
        drop(searching);
        started
    });
    let tree = daemon.client.tree().await.expect("the tree");

    assert!(adopted.is_ok(), "{adopted:?}");
    assert_eq!(in_0_19(&tree), [started.expect("started")]);
}

#[tokio::test]
async fn a_worktree_that_was_made_by_hand_is_found_when_i_adopt_it() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    daemon.machine.disk.checkouts.put(by_hand());

    let adopted = daemon.adopt("/git/kp/by-hand").await.expect("adopted");
    let nowhere = daemon.adopt("/git/kp/nowhere").await;
    let elsewhere = daemon.adopt("/tmp/by-hand").await;

    assert_eq!(adopted.address.to_string(), "kp/by-hand");
    assert_eq!(
        nowhere,
        Err(AdoptWorktreeError::UnknownWorktree {
            path: "/git/kp/nowhere".into()
        })
    );
    assert_eq!(
        elsewhere,
        Err(AdoptWorktreeError::NoProject {
            path: "/tmp/by-hand".into()
        })
    );
}

#[tokio::test]
async fn a_worktree_that_was_made_by_hand_is_found_by_the_next_search() {
    let daemon = Daemon::of_kp(Machine {
        search_every: Some(Duration::from_millis(10)),
        ..Machine::default()
    })
    .await;

    daemon.machine.disk.checkouts.put(by_hand());
    let tree = daemon
        .once(|tree| tree.projects[0].contents.discovered.len() == 2)
        .await;

    let paths = tree.projects[0].contents.discovered.iter();
    assert!(
        paths
            .map(|it| it.worktree.path.as_path())
            .any(|path| path == Path::new("/git/kp/by-hand"))
    );
}

#[tokio::test]
async fn workspaces_whose_work_broke_off_end_their_stream_and_answer_that_they_do_not_run() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let mut stream = daemon.client.follow().await.expect("followed");
    stream.next().await.expect("the snapshot");
    let adopt = || {
        daemon.client.adopt_worktree(AdoptWorktree {
            path: "/git/kp/nowhere".into(),
            name: None,
        })
    };

    daemon.machine.disk.is_broken.store(true, Ordering::SeqCst);
    let while_it_breaks = adopt().await;
    let ended = async { while stream.next().await.is_ok() {} };
    tokio::time::timeout(LONG_ENOUGH, ended)
        .await
        .expect("the stream ends");
    let afterwards = adopt().await;

    for answer in [while_it_breaks, afterwards] {
        assert!(
            matches!(answer, Err(SendError::Unavailable { .. })),
            "{answer:?}"
        );
    }
    assert!(daemon.client.tree().await.is_err());
    let kp = "kp".parse().expect("a project name");
    assert_eq!(daemon.workspaces.left_in(&kp).await, None);
    let start = daemon
        .workspaces
        .start_workspace(AskedBy::Me, fix_inbox(PLATFORM));
    assert_eq!(start.await, None);
}

#[tokio::test]
async fn workspaces_that_did_not_start_say_that_they_are_unavailable() {
    let dir = TempDir::new().expect("a temporary directory");
    let socket = dir.path().join("daemon.sock");
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    plane
        .mount(WorkspacesServer::unavailable())
        .expect("mounted");
    let _server = ControlServer::start(plane, UnixListener::bind(&socket).expect("bound"));
    let control = ControlClient::new(ControlClientConfiguration::new(socket)).expect("a client");

    let answer = WorkspacesClient::new(control)
        .adopt_worktree(AdoptWorktree {
            path: "/git/kp/main".into(),
            name: None,
        })
        .await;

    assert!(
        matches!(answer, Err(SendError::Unavailable { .. })),
        "{answer:?}"
    );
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
    daemon.workspaces.state_projects(of_this_hub(vec![
        project("gmq", &[]),
        project("kp", &[DOCS]),
    ]));
    daemon
        .once(|tree| {
            tree.projects
                .iter()
                .all(|it| it.status == ProjectStatus::Ready)
                && tree.projects.len() == 2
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
async fn a_project_that_is_gone_leaves_the_tree_and_keeps_its_workspaces() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let started = daemon.start(PLATFORM).await.expect("started");

    daemon.workspaces.state_projects(of_this_hub(vec![]));
    daemon.once(|tree| tree.projects.is_empty()).await;
    daemon
        .workspaces
        .state_projects(of_this_hub(vec![project("kp", &[DOCS])]));
    let again = daemon
        .once(|tree| {
            tree.projects
                .iter()
                .any(|kp| kp.status == ProjectStatus::Ready)
        })
        .await;

    assert_eq!(in_0_19(&again), [started]);
}

#[tokio::test]
async fn a_merge_is_asked_for_once_and_a_forge_that_does_not_answer_holds_up_an_end_for_a_moment() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let started = daemon.start(PLATFORM).await.expect("started");
    let path = started.worktrees[0].path.clone();
    let branch = started.worktrees[0].branch.clone().expect("a branch");
    let head = core::HeadAt {
        commit: "1f".repeat(20),
        unpushed: 2,
    };
    daemon.machine.disk.checkouts.commit_on(&path, head.clone());
    let remove = async || {
        let answer = daemon.client.remove_workspace(RemoveWorkspace {
            workspace: started.address.clone(),
            consent: Consent::default(),
            caller: None,
        });
        answer.await.expect("answered")
    };

    let not_answered = remove().await;
    let merged = core::MergedAt::Merged { pull_request: 12 };
    held(&daemon.machine.forge).insert(branch.to_string(), merged);
    let ended = remove().await.expect("removed");

    let Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) = not_answered else {
        panic!("not refused: {not_answered:?}");
    };
    assert_eq!(to_give_up.work[0].unpushed, 2);
    assert_eq!(
        to_give_up.work[0].merged,
        Some(MergedAt::NotAnswered {
            reason: "there was no answer within 20ms".into()
        })
    );
    let asked = core::BranchAt {
        repository: PLATFORM.parse().expect("a repository"),
        branch,
        commit: head.commit,
    };
    assert_eq!(*held(&daemon.machine.asked), [asked.clone(), asked]);
    assert_eq!(
        ended.merged,
        [MergedWorktree {
            path,
            pull_request: 12
        }]
    );
}

#[tokio::test]
async fn a_discovered_worktree_and_a_whole_clone_are_removed_with_the_sessions_that_are_named() {
    let machine = Machine::default();
    machine.disk.checkouts.put(by_hand());
    let by_hand = by_hand().path;
    held(&machine.others).insert(by_hand.join("docs"), "docs".into());
    *held(&machine.disk.left_behind) = Some(LeftBehind {
        path: "/git/kp/.main.cloning-x1Yz".into(),
        reason: "Permission denied".into(),
    });
    let daemon = Daemon::of_kp(machine).await;
    let remove = |end_sessions| {
        daemon.client.remove_worktree(RemoveWorktree {
            path: by_hand.clone(),
            lose_work: BTreeSet::new(),
            end_sessions,
        })
    };

    let occupied = remove(BTreeSet::new()).await.expect("answered");
    let still_there = held(&daemon.machine.others).len();
    let removed = remove(["docs".into()].into()).await;
    let removed = removed.expect("answered").expect("removed");
    let clone = daemon
        .client
        .remove_clone(RemoveClone {
            path: "/git/kp/main".into(),
            lose_work: BTreeSet::new(),
            end_sessions: BTreeSet::new(),
        })
        .await
        .expect("answered")
        .expect("removed");

    assert_eq!(still_there, 1, "a refusal ends nothing");
    assert!(held(&daemon.machine.others).is_empty());
    assert_eq!(
        occupied,
        Err(
            komrade_workspaces_client::RemoveWorktreeError::HoldsSessions {
                path: by_hand.clone(),
                sessions: vec![SessionThere {
                    id: "docs".into(),
                    terminal: "docs".into(),
                }],
            }
        )
    );
    assert_eq!(removed.path, by_hand);
    assert_eq!(clone.path, Path::new("/git/kp/main"));
    let left = clone.left.expect("not all of it could be deleted");
    assert_eq!(left.path, Path::new("/git/kp/.main.cloning-x1Yz"));
    daemon
        .once(|tree| tree.projects[0].contents.discovered.is_empty())
        .await;
}

#[tokio::test]
async fn a_renamed_workspace_is_listed_and_kept_with_its_title() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let started = daemon.start(PLATFORM).await.expect("started");

    let renamed = daemon
        .client
        .rename_workspace(RenameWorkspace {
            workspace: started.address.clone(),
            title: "Roles for everyone".into(),
        })
        .await
        .expect("answered")
        .expect("renamed");

    let expected = Workspace {
        title: "Roles for everyone".into(),
        ..started
    };
    assert_eq!(renamed, expected);
    daemon
        .once(|tree| in_0_19(tree) == std::slice::from_ref(&expected))
        .await;
    let kept = daemon.machine.stores.workspaces();
    let kept = kept.load(&"kp".parse().expect("a name")).await;
    let kept = kept.expect("loaded").workspaces;
    let title = kept
        .iter()
        .find(|it| it.parts().address == expected.address);
    assert_eq!(
        title.expect("kept").parts().title.as_str(),
        "Roles for everyone"
    );
}

#[tokio::test]
async fn a_title_that_is_refused_is_refused_in_the_words_that_i_read() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let started = daemon.start(PLATFORM).await.expect("started");
    let too_long = "é".repeat(61);

    for (title, words) in [
        (" ", "a title says something"),
        (
            &too_long,
            "a title has 60 characters at most, and this one has 61",
        ),
        (
            "Roles\u{7}",
            r#"a title has no control character: "Roles\u{7}""#,
        ),
    ] {
        let rename = RenameWorkspace {
            workspace: started.address.clone(),
            title: title.into(),
        };
        let renamed = daemon.client.rename_workspace(rename).await;
        let refused = renamed.expect("answered").expect_err("refused");
        assert_eq!(refused.to_string(), words);
    }
}

#[tokio::test]
async fn a_record_that_cannot_be_read_is_shown_until_it_is_forgotten() {
    let broken: WorkspaceAddress = "kp/broken".parse().expect("an address");
    let machine = Machine::default();
    machine
        .stores
        .workspaces()
        .break_one(core::UnreadableWorkspace {
            address: broken.clone(),
            directory: None,
            reason: "it is no document".into(),
        });
    let daemon = Daemon::of_kp(machine).await;

    let shown = daemon.client.tree().await.expect("the tree").projects[0]
        .contents
        .unreadable
        .clone();
    let forgotten = daemon
        .client
        .forget_workspace(ForgetWorkspace {
            workspace: broken.clone(),
        })
        .await
        .expect("answered")
        .expect("forgotten");

    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].address, broken);
    assert_eq!(shown[0].reason, "it is no document");
    assert_eq!(forgotten.workspace, broken);
    daemon
        .once(|tree| tree.projects[0].contents.unreadable.is_empty())
        .await;
    let kept = daemon.machine.stores.workspaces();
    let kept = kept.load(&"kp".parse().expect("a name")).await;
    assert!(kept.expect("loaded").retired.contains(&broken));
}

#[tokio::test]
async fn a_clone_is_no_workspace_any_more_once_its_project_is_removed() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let adopted = daemon.adopt("/git/kp/main").await.expect("adopted");
    let name: komrade_kernel::ProjectName = "kp".parse().expect("a project name");

    let left = daemon.workspaces.left_in(&name).await;
    daemon.workspaces.project_removed(name);
    daemon.workspaces.state_projects(of_this_hub(vec![]));
    daemon.once(|tree| tree.projects.is_empty()).await;
    daemon
        .workspaces
        .state_projects(of_this_hub(vec![project("kp", &[DOCS])]));
    let again = daemon
        .once(|tree| {
            tree.projects
                .iter()
                .any(|kp| kp.status == ProjectStatus::Ready)
        })
        .await;

    assert_eq!(left.expect("answered"), Ok(BTreeSet::new()));
    assert_eq!(adopted.address.to_string(), "kp/main");
    let contents = &again.projects[0].contents;
    assert_eq!(contents.workspaces, []);
    assert_eq!(contents.discovered.len(), 1, "it stays on its disk");
    let adopted_again = daemon.adopt("/git/kp/main").await.expect("adopted again");
    assert_eq!(adopted_again.address, adopted.address);
    assert!(adopted.placed_at.is_some());
    assert_eq!(adopted_again.placed_at, adopted.placed_at);
}

/// The build directories once they are what `is_it` looks for.
async fn sizes_once(
    stream: &mut BuildDirectoriesStream,
    is_it: impl Fn(&BuildSizes) -> bool,
) -> BuildSizes {
    let mut sizes = BuildSizes::default();
    let becomes_it = async {
        loop {
            match stream.next().await.expect("the stream goes on") {
                StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                    sizes = snapshot.state;
                }
                StreamMessage::Change(change) => sizes.apply(change.change),
            }
            if is_it(&sizes) {
                return;
            }
        }
    };
    let in_time = tokio::time::timeout(LONG_ENOUGH, becomes_it).await;
    assert!(in_time.is_ok(), "the sizes are something else: {sizes:?}");
    sizes
}

#[tokio::test]
async fn build_directories_are_measured_while_somebody_looks_and_again_once_they_are_cleaned() {
    let main = Path::new("/git/kp/main");
    let machine = Machine::default();
    machine.disk.checkouts.build_in(main, 5);
    held(&machine.disk.with_a_repository).insert(main.join("target"));
    let daemon = Daemon::of_kp(machine).await;
    let of = |project: &str| BuildDirectoriesIn {
        project: Some(project.parse().expect("a project name")),
    };
    let clean = |path: &Path| {
        let path = path.to_path_buf();
        daemon
            .client
            .clean_build_directories(CleanBuildDirectories { path })
    };

    let while_nobody_looked = *held(&daemon.machine.disk.measured);
    let kp = of("kp");
    let mut stream = daemon
        .client
        .follow_build_directories(&kp)
        .await
        .expect("followed");
    let is = |bytes| {
        move |sizes: &BuildSizes| {
            let [size] = sizes.worktrees.as_slice() else {
                return false;
            };
            size.path == main && size.bytes == bytes
        }
    };
    sizes_once(&mut stream, is(5)).await;
    let cleaned = clean(main).await.expect("answered").expect("cleaned");
    sizes_once(&mut stream, is(0)).await;
    let elsewhere = clean(Path::new("/git/elsewhere")).await.expect("answered");

    assert_eq!(while_nobody_looked, 0);
    assert_eq!(cleaned.bytes, 5);
    assert_eq!(cleaned.kept, [main.join("target")]);
    assert_eq!(
        elsewhere,
        Err(CleanBuildDirectoriesError::UnknownWorktree {
            path: "/git/elsewhere".into()
        })
    );
    let mut unknown = daemon
        .client
        .follow_build_directories(&of("nowhere"))
        .await
        .expect("followed");
    let ended = unknown.next().await.expect_err("no such project");
    assert!(matches!(*ended, SubjectStreamError::NotKnown));
}

/// The files of a worktree once they are listed at `paths`.
async fn files_once(stream: &mut WorktreeFilesStream, files: &mut FileList, paths: &[&str]) {
    let becomes_it = async {
        while !matches!(files, FileList::Listed { paths: now, left_out: 0 } if now == paths) {
            match stream.next().await.expect("the stream goes on") {
                StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                    *files = snapshot.state;
                }
                StreamMessage::Change(change) => files.apply(change.change),
            }
        }
    };
    let in_time = tokio::time::timeout(LONG_ENOUGH, becomes_it).await;
    assert!(in_time.is_ok(), "the files are something else: {files:?}");
}

#[tokio::test]
async fn the_files_of_a_worktree_are_read_while_somebody_looks_and_again_when_git_writes_them() {
    let main = Path::new("/git/kp/main");
    let machine = Machine::default();
    let track = |daemon: &Daemon, paths: &[&str]| {
        let checkouts = &daemon.machine.disk.checkouts;
        checkouts.track(main, paths.iter().map(PathBuf::from));
    };
    let daemon = Daemon::of_kp(machine).await;
    track(&daemon, &["src/lib.rs", "Cargo.toml"]);
    let of = |path: &Path| FilesIn { path: path.into() };

    let while_nobody_looked = *held(&daemon.machine.disk.indexes_opened);
    let followed = daemon.client.follow_worktree_files(&of(main)).await;
    let mut stream = followed.expect("followed");
    let mut files = FileList::default();
    files_once(&mut stream, &mut files, &["Cargo.toml", "src/lib.rs"]).await;
    track(&daemon, &["src/api.rs", "src/lib.rs"]);
    files_once(&mut stream, &mut files, &["src/api.rs", "src/lib.rs"]).await;

    assert_eq!(while_nobody_looked, 0);
    let elsewhere = of(Path::new("/etc"));
    let followed = daemon.client.follow_worktree_files(&elsewhere).await;
    let mut unknown = followed.expect("followed");
    let ended = unknown.next().await.expect_err("no worktree");
    assert!(matches!(*ended, SubjectStreamError::NotKnown));
}

#[tokio::test]
async fn what_is_in_no_project_is_listed_with_its_configured_project_measured_cleaned_and_removed()
{
    let path = Path::new("/git/notes/authz");
    let worktree = of_the_platform("/git/notes/authz", "authz", core::WorktreeKind::Linked);
    let machine = Machine::default();
    machine.disk.checkouts.put(worktree.clone());
    machine.disk.checkouts.build_in(path, 7);
    machine.outside.hold(vec![core::OutsideWorktree {
        worktree,
        configured_project: Some(core::InConfiguredProject {
            name: "notes".into(),
            aliases: vec!["n".into()],
            directory: "/git/notes".into(),
        }),
    }]);
    let daemon = Daemon::on(Arc::new(machine), vec![]);

    let tree = daemon.once(|tree| !tree.outside.is_empty()).await;
    let mut stream = daemon
        .client
        .follow_build_directories(&BuildDirectoriesIn::default())
        .await
        .expect("followed");
    let takes = |bytes| move |sizes: &BuildSizes| matches!(sizes.worktrees.as_slice(), [it] if it.bytes == bytes);
    let sizes = sizes_once(&mut stream, takes(7)).await;
    let clean = CleanBuildDirectories { path: path.into() };
    let cleaned = daemon.client.clean_build_directories(clean).await;
    sizes_once(&mut stream, takes(0)).await;
    let remove = RemoveWorktree {
        path: path.into(),
        lose_work: BTreeSet::new(),
        end_sessions: BTreeSet::new(),
    };
    let removed = daemon.client.remove_worktree(remove).await;
    daemon.machine.outside.hold(vec![]);

    let project = tree.outside[0]
        .configured_project
        .as_ref()
        .expect("it is in one");
    assert_eq!(tree.outside[0].worktree.path, path);
    assert_eq!(project.aliases, ["n"]);
    let [directory] = sizes.worktrees[0].directories.as_slice() else {
        panic!("not one: {sizes:?}");
    };
    assert_eq!(directory.path, Path::new("target"));
    assert_eq!(cleaned.expect("answered").expect("cleaned").bytes, 7);
    removed.expect("answered").expect("removed");
    daemon.once(|tree| tree.outside.is_empty()).await;
}

#[tokio::test]
async fn what_somebody_made_in_no_project_is_seen_while_the_tree_is_followed() {
    let machine = Machine {
        search_outside_every: Some(Duration::from_millis(20)),
        ..Machine::default()
    };
    let daemon = Daemon::on(Arc::new(machine), vec![]);
    let machine = Arc::clone(&daemon.machine);
    let made = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let worktree = of_the_platform("/git/notes", "notes", core::WorktreeKind::Clone);
        let configured_project = None;
        machine.outside.hold(vec![core::OutsideWorktree {
            worktree,
            configured_project,
        }]);
    });

    let tree = daemon.once(|tree| !tree.outside.is_empty()).await;

    made.await.expect("it was made");
    assert_eq!(tree.outside[0].configured_project, None);
}

#[tokio::test]
async fn what_is_in_no_project_is_looked_for_once_until_somebody_looks() {
    let machine = Machine {
        search_every: Some(Duration::from_millis(5)),
        ..Machine::default()
    };
    let daemon = Daemon::on(Arc::new(machine), vec![]);
    let looked = || *held(&daemon.machine.looked_outside);
    let looked_more_than = async |times: usize| {
        let looking = async {
            while looked() <= times {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        let looking = tokio::time::timeout(Duration::from_secs(10), looking).await;
        looking.expect("it is looked for");
    };

    looked_more_than(0).await;
    daemon.workspaces.search_outside_now();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(looked(), 1, "only as the daemon starts");

    daemon.workspaces.followed_elsewhere(1);
    looked_more_than(2).await;
}

/// What a follower is told first, and the tree once the search that this begins has ended.
async fn first_and_then(daemon: &Daemon) -> (Tree, Tree) {
    let mut stream = daemon.client.follow().await.expect("followed");
    let StreamMessage::Snapshot(first) = stream.next().await.expect("a snapshot") else {
        panic!("a stream begins with a snapshot");
    };
    let mut tree = first.state.clone();
    let ends = async {
        while tree.search != TreeSearch::Done {
            let message = stream.next().await.expect("the stream goes on");
            if let StreamMessage::Change(change) = message {
                tree.apply(change.change);
            }
        }
    };
    let ended = tokio::time::timeout(LONG_ENOUGH, ends).await;
    ended.expect("the search ends");
    (first.state, tree)
}

#[tokio::test]
async fn the_first_list_after_a_rest_says_that_it_is_searched_again_and_then_what_was_found() {
    let in_none = |path: &str| core::OutsideWorktree {
        worktree: of_the_platform(path, "notes", core::WorktreeKind::Clone),
        configured_project: None,
    };
    let machine = Machine::default();
    machine.outside.hold(vec![in_none("/git/old")]);
    let daemon = Daemon::on(Arc::new(machine), vec![]);
    // Nobody follows: whoever does begins a search.
    let searched = async {
        while daemon
            .workspaces
            .snapshot()
            .await
            .expect("a tree")
            .state
            .search
            != TreeSearch::Done
        {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    let searched = tokio::time::timeout(LONG_ENOUGH, searched).await;
    searched.expect("the first search ends");
    daemon.machine.outside.hold(vec![in_none("/git/new")]);

    let (first, then) = first_and_then(&daemon).await;

    assert_eq!(first.search, TreeSearch::Again);
    assert_eq!(first.outside[0].worktree.path, Path::new("/git/old"));
    assert_eq!(then.outside.len(), 1);
    assert_eq!(then.outside[0].worktree.path, Path::new("/git/new"));
}

/// The changes of `workspace` beside its first pane.
fn changes_beside(workspace: &WorkspaceAddress) -> PlaceTab {
    PlaceTab {
        workspace: workspace.clone(),
        sessions: vec!["a1b2c3d4".into()],
        tab: PaneTab::Changes,
        at: TabPlace::Beside {
            pane: PaneId(1),
            way: Way::Down,
        },
    }
}

/// The layouts as a client that comes now is told them.
async fn layouts(daemon: &Daemon) -> LayoutList {
    let mut stream = daemon.client.follow_layouts().await.expect("followed");
    let first = tokio::time::timeout(LONG_ENOUGH, stream.next()).await;
    match first.expect("told in time").expect("a message") {
        StreamMessage::Snapshot(snapshot) => snapshot.state,
        other => panic!("the snapshot comes first: {other:?}"),
    }
}

#[tokio::test]
async fn how_panes_are_laid_out_is_the_same_for_every_client_and_after_a_restart() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let main = daemon.adopt("/git/kp/main").await.expect("adopted").address;

    let placed = daemon.client.place_tab(changes_beside(&main)).await;
    let placed = placed.expect("answered").expect("placed");
    let nothing_new = daemon.client.share_split(ShareSplit {
        workspace: main.clone(),
        split: SplitId(3),
        share: 500_000,
    });
    let nothing_new = nothing_new.await.expect("answered").expect("as it was");
    let share = ShareSplit {
        workspace: main.clone(),
        split: SplitId(3),
        share: 300_000,
    };
    let shared = daemon.client.share_split(share.clone()).await;
    let shared = shared.expect("answered").expect("shared");
    let gone = ShareSplit {
        split: SplitId(9),
        ..share.clone()
    };
    let gone = daemon.client.share_split(gone).await.expect("answered");
    let nothing = ShareSplit { share: 0, ..share };
    let nothing = daemon.client.share_split(nothing).await.expect("answered");
    let seen = layouts(&daemon).await;
    let machine = Arc::clone(&daemon.machine);
    let is_kept = async {
        loop {
            let kept = core::LayoutStore::load(machine.stores.layouts()).await;
            let kept = kept.expect("loaded");
            let share = kept.first().and_then(|kept| match kept.root() {
                core::PaneTree::Split(split) => Some(split.share.millionths()),
                core::PaneTree::Pane(_) => None,
            });
            if share == Some(300_000) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let in_time = tokio::time::timeout(LONG_ENOUGH, is_kept).await;
    in_time.expect("the last change is kept");
    drop(daemon);
    let next = Daemon::on(machine, vec![project("kp", &[DOCS])]);

    let PaneTree::Split(split) = &placed.layout.root else {
        panic!("two panes: {placed:?}");
    };
    assert_eq!((split.id, split.share), (SplitId(3), 500_000));
    let split = SplitId(9);
    assert_eq!(gone, Err(ChangeLayoutError::UnknownSplit { split }));
    assert_eq!(nothing, Err(ChangeLayoutError::BadShare { share: 0 }));
    assert_eq!(nothing_new, placed);
    assert_eq!(shared.run, placed.run);
    assert_eq!(shared.revision, placed.revision.next());
    assert_eq!(seen.of(&main), Some(&shared.layout));
    assert_eq!(layouts(&next).await, seen);
}

#[tokio::test]
async fn panes_are_laid_out_while_a_repository_is_cloned() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let main = daemon.adopt("/git/kp/main").await.expect("adopted").address;
    let cloning = daemon.machine.disk.cloning.lock().await;

    let start = daemon.start(DOCS);
    let meanwhile = async {
        daemon.machine.disk.clone_asked.notified().await;
        let placed = daemon.client.place_tab(changes_beside(&main));
        let placed = tokio::time::timeout(LONG_ENOUGH, placed).await;
        drop(cloning);
        placed.expect("it waits for no clone").expect("answered")
    };
    let (_, placed) = tokio::join!(start, meanwhile);

    assert!(placed.is_ok(), "{placed:?}");
}

#[tokio::test]
async fn the_layout_of_no_workspace_and_layouts_that_were_not_read_are_not_changed() {
    let machine = Machine::default();
    machine.stores.workspaces().break_layouts("a bad disk");
    let daemon = Daemon::of_kp(machine).await;
    let main = daemon.adopt("/git/kp/main").await.expect("adopted").address;
    let other: WorkspaceAddress = "kp/other".parse().expect("an address");

    let unknown = daemon.client.place_tab(changes_beside(&other)).await;
    let not_read = daemon.client.place_tab(changes_beside(&main)).await;

    assert_eq!(
        unknown.expect("answered"),
        Err(ChangeLayoutError::UnknownWorkspace { workspace: other })
    );
    let not_read = not_read.expect("answered");
    assert!(
        matches!(&not_read, Err(ChangeLayoutError::NotRead { .. })),
        "{not_read:?}"
    );
    let known = layouts(&daemon).await;
    assert_eq!(known.layouts, []);
    assert!(
        known
            .not_read
            .is_some_and(|reason| reason.contains("a bad disk"))
    );
}

#[tokio::test]
async fn layouts_that_were_not_read_are_read_again_with_the_next_change() {
    let machine = Machine::default();
    let kept = changed(cut_off(), |it| {
        it.address = "kp/main".parse().expect("an address");
        it.directory = WorkspaceDir::new(Path::new("main")).expect("a directory");
        it.unfinished = None;
    });
    let store = machine.stores.workspaces();
    WorkspaceStore::save(store, &kept).await.expect("saved");
    let layout = core::PaneLayout::new(kept.parts().address.clone());
    core::LayoutStore::save(store, &layout)
        .await
        .expect("saved");
    store.break_layouts("a bad disk");
    let daemon = Daemon::of_kp(machine).await;
    let mut stream = daemon.client.follow_layouts().await.expect("followed");
    let mut next = async || {
        let message = tokio::time::timeout(LONG_ENOUGH, stream.next()).await;
        message.expect("told in time").expect("a message")
    };
    let StreamMessage::Snapshot(first) = next().await else {
        panic!("the snapshot comes first");
    };
    let mut held = first.state;
    let was_not_read = held.not_read.is_some();

    daemon.machine.stores.workspaces().mend_layouts();
    let placed = daemon
        .client
        .place_tab(changes_beside(&kept.parts().address))
        .await;
    let placed = placed.expect("answered").expect("placed");
    let StreamMessage::Change(read) = next().await else {
        panic!("they were read");
    };
    held.apply(read.change);
    let after_it_was_read = held.clone();
    let StreamMessage::Change(changed) = next().await else {
        panic!("one is another");
    };
    held.apply(changed.change);

    assert!(was_not_read);
    assert_eq!(after_it_was_read.not_read, None);
    assert_eq!(after_it_was_read.layouts.len(), 1);
    assert_eq!(changed.revision, placed.revision);
    assert_eq!(held.of(&kept.parts().address), Some(&placed.layout));
}

#[tokio::test]
async fn a_session_without_a_record_leaves_its_layout_as_the_daemon_starts() {
    let daemon = Daemon::of_kp(Machine::default()).await;
    let main = daemon.adopt("/git/kp/main").await.expect("adopted").address;
    let placed = daemon.client.place_tab(changes_beside(&main)).await;
    placed.expect("answered").expect("placed");

    let with_it = BTreeSet::from([SessionId::from("a1b2c3d4"), SessionId::from("b2c3d4e5")]);
    daemon.workspaces.sessions_recorded(with_it);
    let kept = layouts(&daemon).await;
    daemon.workspaces.sessions_recorded(BTreeSet::new());
    let without = layouts(&daemon).await;

    let tabs = |list: &LayoutList| -> Vec<PaneTab> {
        let panes = list.of(&main).expect("a layout").root.panes();
        panes.iter().flat_map(|pane| pane.tabs.clone()).collect()
    };
    let session = PaneTab::Session {
        id: "a1b2c3d4".into(),
    };
    assert_eq!(tabs(&kept), [session, PaneTab::Changes]);
    assert_eq!(tabs(&without), [PaneTab::Changes]);
}
