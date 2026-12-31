//! Workspaces that start, that a repository joins and that end over worktrees that git made, in repositories in a temporary directory, asked for through their
//! client.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::slice;
use std::time::Duration;

use komrade_control_api::RunId;
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_kernel::{
    BranchName, ItemNumber, MachineName, NamedRepository, RemoteUrl, Repository, SessionId,
    WorkspaceAddress,
};
use komrade_workspaces::{
    self as core, BranchNaming, BuildDirectoriesError, BuildDirectory, Checkouts, Cleaned,
    CloneToRemove, EnrollError, FetchBranchError, FoundCheckouts, HubProject, LeftBehind,
    MadeWorktree, MakeCloneError, MakeWorktreeError, MemoryOutside, MemoryWorkspaceStores,
    Occupants, Premises, ReadTakenError, ReadWorktreeError, RemoveWorktreeError, TakeBackError,
    Taken, VacateError, WorkAt, WorkspaceStore, WorkspaceStores, WorktreeToMake, WorktreeToRemove,
};
use komrade_workspaces_client::{
    AddRepository, AddRepositoryError, ArchiveWorkspace, AskForge, Consent, EndWorkspaceError,
    Ended, NestedWork, Placement, ProjectStatus, Proposal, ProposeWorkspace, RemoveClone,
    RemoveWorkspace, RemoveWorktree, RemoveWorktreeError as RemoveWorktreeRefused, StartOn,
    StartWorkspace, StartWorkspaceError, ToGiveUp, Workspace, WorkspacesClient,
};
use komrade_workspaces_conformance::{a_workspace, changed};
use komrade_workspaces_git::{GitCheckouts, GitIndex};
use komrade_workspaces_server::{
    StatedProjects, WorkspacesContext, WorkspacesEvents, WorkspacesServer,
};
use tempfile::TempDir;
use tokio::net::UnixListener;

/// After this a test fails, instead of waiting for good.
const LONG_ENOUGH: Duration = Duration::from_secs(30);

struct Parts {
    stores: MemoryWorkspaceStores,
    checkouts: Disk,
}

/// The disk, as git and komrade see it, but for the forge: a repository is cloned from the directory `forge` in place
/// of its host.
struct Disk {
    forge: PathBuf,
}

impl Checkouts for Disk {
    type Index = GitIndex;

    async fn index(&self, path: &Path) -> Result<GitIndex, core::TrackedFilesError> {
        GitCheckouts.index(path).await
    }

    async fn find(&self, directory: &Path, projects: &[PathBuf]) -> FoundCheckouts {
        GitCheckouts.find(directory, projects).await
    }

    async fn taken(
        &self,
        clones: &[PathBuf],
        folder: &Path,
        compare: &BTreeSet<BranchName>,
    ) -> Result<Taken, ReadTakenError> {
        GitCheckouts.taken(clones, folder, compare).await
    }

    async fn make_clone(
        &self,
        url: &RemoteUrl,
        path: &Path,
    ) -> Result<Option<BranchName>, MakeCloneError> {
        let from = self.forge.join(url.repository().name());
        let to = path.to_str().expect("text");
        git(&from, &["clone", "--quiet", ".", to]);
        git(path, &["remote", "set-url", "origin", url.as_str()]);
        // The clone that is there now is the one.
        GitCheckouts.make_clone(url, path).await
    }

    async fn fetch_branch(
        &self,
        clone: &Path,
        branch: &BranchName,
    ) -> Result<(), FetchBranchError> {
        GitCheckouts.fetch_branch(clone, branch).await
    }

    async fn make(&self, worktree: &WorktreeToMake) -> Result<MadeWorktree, MakeWorktreeError> {
        GitCheckouts.make(worktree).await
    }

    async fn take_back(
        &self,
        worktree: &WorktreeToMake,
        made: &MadeWorktree,
        within: &Path,
    ) -> Result<(), TakeBackError> {
        GitCheckouts.take_back(worktree, made, within).await
    }

    async fn work_in(
        &self,
        path: &Path,
        within: &Path,
        places: &BTreeMap<PathBuf, WorkspaceAddress>,
    ) -> Result<WorkAt, ReadWorktreeError> {
        GitCheckouts.work_in(path, within, places).await
    }

    async fn remove(
        &self,
        worktree: &WorktreeToRemove,
        within: &Path,
    ) -> Result<(), RemoveWorktreeError> {
        GitCheckouts.remove(worktree, within).await
    }

    async fn work_in_clone(
        &self,
        path: &Path,
        within: &Path,
        places: &BTreeMap<PathBuf, WorkspaceAddress>,
    ) -> Result<WorkAt, ReadWorktreeError> {
        GitCheckouts.work_in_clone(path, within, places).await
    }

    async fn remove_clone(
        &self,
        clone: &CloneToRemove,
        within: &Path,
    ) -> Result<Option<LeftBehind>, RemoveWorktreeError> {
        GitCheckouts.remove_clone(clone, within).await
    }

    async fn resolve(&self, paths: &BTreeSet<PathBuf>) -> BTreeMap<PathBuf, PathBuf> {
        GitCheckouts.resolve(paths).await
    }

    async fn measure_build_directories(
        &self,
        path: &Path,
    ) -> Result<Vec<BuildDirectory>, BuildDirectoriesError> {
        GitCheckouts.measure_build_directories(path).await
    }

    async fn clean_build_directories(&self, path: &Path) -> Result<Cleaned, BuildDirectoriesError> {
        GitCheckouts.clean_build_directories(path).await
    }

    async fn remove_if_empty(&self, directory: &Path) -> Option<LeftBehind> {
        GitCheckouts.remove_if_empty(directory).await
    }

    async fn is_there(&self, path: &Path) -> bool {
        GitCheckouts.is_there(path).await
    }
}

impl WorkspacesContext for Parts {
    type Stores = MemoryWorkspaceStores;
    type Checkouts = Disk;

    fn stores(&self) -> &MemoryWorkspaceStores {
        &self.stores
    }

    fn checkouts(&self) -> &Disk {
        &self.checkouts
    }

    fn branch_naming(&self) -> BranchNaming {
        BranchNaming::default()
    }

    fn search_every(&self) -> Duration {
        Duration::from_hours(1)
    }
}

/// The forges, which know nothing.
struct Nobody;

/// What komrade runs in any directory.
type There = Result<BTreeSet<core::Occupant>, core::ReadOccupantsError>;

struct Sessions(There);

fn claude() -> core::Occupant {
    core::Occupant {
        id: "claude".into(),
        name: "claude".to_owned(),
    }
}

impl Occupants for Sessions {
    async fn enroll(&self, _: &WorkspaceAddress, _: &Path) -> Result<(), EnrollError> {
        Ok(())
    }

    async fn vacate(
        &self,
        _: &komrade_kernel::AskedBy,
        _: &WorkspaceAddress,
        _: &Premises,
        _: &core::MayEnd,
        _: Option<&komrade_workspaces::Caller>,
    ) -> Result<(), VacateError> {
        Ok(())
    }

    async fn of_workspace(
        &self,
        _: &WorkspaceAddress,
        _: &Premises,
    ) -> Result<BTreeMap<core::Occupant, core::AgentIs>, core::ReadOccupantsError> {
        Ok(BTreeMap::new())
    }

    async fn within(&self, _: &Path) -> There {
        self.0.clone()
    }

    async fn end(
        &self,
        _: &komrade_kernel::AskedBy,
        _: &Path,
        _: &BTreeSet<SessionId>,
    ) -> Result<(), core::EndOccupantsError> {
        Ok(())
    }
}

impl core::Merges for Nobody {
    async fn merged_at(&self, _: &core::BranchAt) -> core::MergedAt {
        core::MergedAt::NoForge
    }
}

impl core::ForgeItems for Nobody {
    async fn look_up(
        &self,
        _: ItemNumber,
        repositories: &BTreeSet<Repository>,
        _: komrade_workspaces::AskForge,
    ) -> BTreeMap<Repository, core::LookedUp> {
        let in_one = |repository: &Repository| (repository.clone(), core::LookedUp::NoForge);
        repositories.iter().map(in_one).collect()
    }

    async fn titles(
        &self,
        _: &core::TitleWords,
        _: &BTreeSet<Repository>,
        _: komrade_workspaces::AskForge,
    ) -> core::FoundTitles {
        core::FoundTitles::default()
    }
}

fn git(directory: &Path, args: &[&str]) {
    git_says(directory, args);
}

fn git_says(directory: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        // Its upkeep would go on in the background, in a directory that the test removes.
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The clone of `github.com/acme/<name>` in `project`, with nothing that is on no remote.
fn clone_in(project: &Path, name: &str) -> PathBuf {
    let clone = project.join(name);
    fs::create_dir_all(&clone).expect("a directory");
    git(&clone, &["init", "--quiet", "--initial-branch", "main"]);
    git(
        &clone,
        &["commit", "--quiet", "--allow-empty", "-m", "first"],
    );
    let origin = format!("git@github.com:acme/{name}.git");
    git(&clone, &["remote", "add", "origin", &origin]);
    git(&clone, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    clone
}

/// The same with its worktree on `feat/authz` in the directory of the workspace `authz`, which is returned.
fn clone_with_a_worktree(project: &Path, name: &str) -> PathBuf {
    let (clone, worktree) = (clone_in(project, name), project.join("authz").join(name));
    let path = worktree.to_str().expect("text");
    git(
        &clone,
        &["worktree", "add", "--quiet", "-b", "feat/authz", path],
    );
    worktree
}

fn laptop() -> MachineName {
    "laptop".parse().expect("a machine name")
}

/// `kp/authz` on the platform and the docs.
fn authz() -> core::Workspace {
    authz_on(&["platform", "docs"])
}

fn authz_on(repositories: &[&str]) -> core::Workspace {
    let repositories = repositories.iter().map(|name| core::WorkspaceRepository {
        repository: format!("github.com/acme/{name}")
            .parse()
            .expect("a repository"),
        branches: vec!["feat/authz".parse().expect("a branch")],
        base: None,
    });
    a_workspace("kp/authz", |it| {
        it.layout = core::Layout::HoldsWorktrees;
        it.repositories = repositories.collect();
    })
}

async fn remove(
    client: &WorkspacesClient,
    forget: &[&Path],
    lose_work: &[&Path],
) -> Result<Ended, EndWorkspaceError> {
    let places = |paths: &[&Path]| paths.iter().map(|path| path.to_path_buf()).collect();
    let consent = Consent {
        forget: places(forget),
        lose_work: places(lose_work),
        ..Consent::default()
    };
    let workspace = authz().into_parts().address;
    let answer = client.remove_workspace(RemoveWorkspace {
        workspace,
        consent,
        caller: None,
    });
    answer.await.expect("answered")
}

/// The worktrees with work, and those that were not found, that an end was refused for.
fn needed(refused: Result<Ended, EndWorkspaceError>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    match refused {
        Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. })
            if to_give_up.not_read.is_empty() =>
        {
            (
                to_give_up.work.into_iter().map(|it| it.path).collect(),
                to_give_up.not_found.into_iter().map(|it| it.path).collect(),
            )
        }
        other => panic!("not refused for work or a missing worktree: {other:?}"),
    }
}

/// The workspaces of a daemon with the project `kp`, which has the workspace `kp/authz`.
struct Served {
    client: WorkspacesClient,
    _server: ControlServer,
    _events: WorkspacesEvents,
}

impl Served {
    /// With the directory of the project at `project`, once that was searched.
    async fn over(root: &Path, project: &Path) -> Self {
        Self::with_sessions(Ok(BTreeSet::new()), root, project).await
    }

    /// The same while komrade runs what is `there`.
    async fn with_sessions(there: There, root: &Path, project: &Path) -> Self {
        Self::start(vec![authz()], BTreeSet::new(), there, root, project).await
    }

    /// The same with `kept` as its workspace. The project has `github.com/acme/widgets` too, which is at `forge/widgets`
    /// below `root`.
    async fn with(kept: core::Workspace, root: &Path, project: &Path) -> Self {
        let widgets = "github.com/acme/widgets".parse().expect("a repository");
        Self::start(
            vec![kept],
            BTreeSet::from([widgets]),
            Ok(BTreeSet::new()),
            root,
            project,
        )
        .await
    }

    async fn start(
        kept: Vec<core::Workspace>,
        repositories: BTreeSet<NamedRepository>,
        there: There,
        root: &Path,
        project: &Path,
    ) -> Self {
        let stores = MemoryWorkspaceStores::default();
        for workspace in &kept {
            stores.workspaces().save(workspace).await.expect("kept");
        }
        let hub = HubProject {
            codes: BTreeMap::new(),
            name: "kp".parse().expect("a project name"),
            aliases: BTreeSet::new(),
            directory: Some(project.to_path_buf()),
            repositories,
            default_repositories: BTreeSet::new(),
        };
        let run = RunId::from_random_bits(7);
        let (workspaces, events) = WorkspacesServer::start(
            Parts {
                stores,
                checkouts: Disk {
                    forge: root.join("forge"),
                },
            },
            Sessions(there),
            Nobody,
            MemoryOutside::default(),
            laptop(),
            StatedProjects {
                projects: vec![hub],
                ..StatedProjects::default()
            },
            run,
        );
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(workspaces).expect("mounted");
        let socket = root.join("daemon.sock");
        let server = ControlServer::start(plane, UnixListener::bind(&socket).expect("bound"));
        let control =
            ControlClient::new(ControlClientConfiguration::new(socket)).expect("a client");
        let client = WorkspacesClient::new(control);
        let is_ready = async {
            while client.tree().await.expect("the tree").projects[0].status != ProjectStatus::Ready
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(LONG_ENOUGH, is_ready)
            .await
            .expect("the project was not searched");
        Self {
            client,
            _server: server,
            _events: events,
        }
    }
}

#[tokio::test]
async fn work_that_comes_back_survives_the_consent_to_lose_that_of_another_worktree() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    let platform = clone_with_a_worktree(&project, "platform");
    let docs = clone_with_a_worktree(&project, "docs");
    let away = root.join("away");
    let mine = |worktree: &Path| worktree.join("mine");
    fs::write(mine(&platform), "of the platform").expect("written");
    fs::write(mine(&docs), "of the docs").expect("written");
    fs::rename(&platform, &away).expect("moved");
    // That one is gone has no proof while a clone in the project cannot be read.
    fs::create_dir_all(project.join("unreadable/.git")).expect("a directory");

    let served = Served::over(&root, &project).await;
    let client = &served.client;

    let told = remove(client, &[], &[]).await;
    fs::rename(&away, &platform).expect("moved back");
    let to_lose = remove(client, &[], &[&docs]).await;
    let to_forget_too = remove(client, &[&platform], &[&docs]).await;
    let survived = [&platform, &docs].map(|path| fs::read_to_string(mine(path)).ok());
    fs::rename(&platform, &away).expect("moved");
    let project_away = root.join("kp-away");
    fs::rename(&project, &project_away).expect("moved");
    let without_directory = remove(client, &[&platform, &docs], &[&platform, &docs]).await;
    fs::rename(&project_away, &project).expect("moved back");
    let ended = remove(client, &[&platform], &[&docs]).await;

    assert_eq!(needed(told), (vec![docs.clone()], vec![platform.clone()]));
    let both = (vec![platform.clone(), docs.clone()], vec![]);
    assert_eq!(needed(to_lose), both);
    assert_eq!(needed(to_forget_too), both);
    assert_eq!(
        survived,
        [Some("of the platform".into()), Some("of the docs".into())]
    );
    assert!(
        matches!(without_directory, Err(EndWorkspaceError::NotEnded { .. })),
        "{without_directory:?}"
    );
    assert_eq!(ended.expect("removed").nothing_at, [platform]);
    assert!(!docs.exists());
    assert!(mine(&away).exists());
    let after = client.tree().await.expect("the tree");
    assert_eq!(after.projects[0].contents.workspaces, []);
}

#[tokio::test]
async fn a_nested_repository_that_came_after_i_was_told_is_told_too_and_nothing_goes() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    let platform = clone_with_a_worktree(&project, "platform");
    let docs = clone_with_a_worktree(&project, "docs");
    let nested_at = |name: &str| {
        let path = docs.join(name);
        fs::create_dir_all(&path).expect("a directory");
        git(&path, &["init", "--quiet"]);
        path
    };
    let first = nested_at("first");
    let served = Served::over(&root, &project).await;
    let client = &served.client;

    let told = remove(client, &[], &[]).await;
    let second = nested_at("second");
    let agreed = [docs.as_path(), &first];
    let refused = remove(client, &[], &agreed).await;
    let are_kept = [&platform, &first, &second].map(|path| path.join(".git").exists());
    fs::write(first.join("mine"), "since I was told").expect("written");
    let ended = remove(client, &[], &[docs.as_path(), &first, &second]).await;

    assert_eq!(nested(told), slice::from_ref(&first));
    assert_eq!(nested(refused), [first, second]);
    assert_eq!(are_kept, [true; 3]);
    assert!(ended.is_ok(), "{ended:?}");
    assert!(!platform.exists() && !docs.exists());
}

/// The nested repositories that an end was refused for.
fn nested(refused: Result<Ended, EndWorkspaceError>) -> Vec<PathBuf> {
    match refused {
        Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) => {
            to_give_up.nested.into_iter().map(|it| it.path).collect()
        }
        other => panic!("not refused: {other:?}"),
    }
}

/// `kp/links` on `branch`, in the platform and the docs.
fn links(branch: StartOn) -> StartWorkspace {
    StartWorkspace {
        project: "kp".parse().expect("a project name"),
        folders: vec![],
        prompt: "links".into(),
        name: None,
        branch: Some(branch),
        repositories: vec![],
        base: None,
        parent: None,
        placement: Placement::Anywhere,
    }
}

/// Has every worktree of `clone` fail, once git made its branch and its files, and `also` ran in it, for as long as the
/// hook is there that is returned.
fn fails_to_check_out(root: &Path, clone: &Path, also: &str) -> PathBuf {
    let hooks = root.join("hooks");
    fs::create_dir_all(&hooks).expect("a directory");
    git(
        clone,
        &["config", "core.hooksPath", hooks.to_str().expect("text")],
    );
    let hook = hooks.join("post-checkout");
    // A process that another test starts would have a file that is open here for a moment, and Linux runs no program that
    // is open for writing. So another process writes it.
    let write = "printf '#!/bin/sh\\n%s\\nexit 3\\n' \"$2\" > \"$1\" && chmod 755 \"$1\"";
    let written = Command::new("sh")
        .args(["-c", write, "sh"])
        .arg(&hook)
        .arg(also)
        .status()
        .expect("sh runs");
    assert!(written.success(), "the hook was not written");
    hook
}

#[tokio::test]
async fn a_workspace_of_which_one_worktree_fails_leaves_nothing_and_is_made_by_the_next_try() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    clone_with_a_worktree(&project, "platform");
    clone_with_a_worktree(&project, "docs");
    let clones = [project.join("docs"), project.join("platform")];
    let refs = || {
        clones
            .each_ref()
            .map(|clone| git_says(clone, &["for-each-ref"]))
    };
    let before = refs();
    // The last one that is made.
    let hook = fails_to_check_out(&root, &clones[1], ":");
    let served = Served::over(&root, &project).await;
    let start = || {
        let branch = StartOn::New("fix/links".parse().expect("a branch"));
        served.client.start_workspace(links(branch))
    };

    let failed = start().await.expect("answered");
    let (after, is_there) = (refs(), project.join("links").exists());
    let tree = served.client.tree().await.expect("the tree");
    fs::remove_file(&hook).expect("removed");
    let made = start().await.expect("answered");

    let Err(StartWorkspaceError::NotStarted { reason }) = failed else {
        panic!("nothing of it is there: {failed:?}");
    };
    assert!(!reason.contains("was not removed"), "{reason}");
    assert_eq!(after, before);
    assert!(!is_there);
    assert_eq!(tree.projects[0].contents.workspaces.len(), 1);
    let made = made.expect("made");
    assert_eq!(made.address.to_string(), "kp/links");
    assert_eq!(made.worktrees.len(), 2);
}

#[tokio::test]
async fn a_worktree_is_not_taken_back_while_a_session_is_in_its_workspace_or_may_be() {
    let not_known = core::ReadOccupantsError {
        reason: "tmux does not answer".to_owned(),
    };
    for (there, why) in [
        (Ok(BTreeSet::from([claude()])), "`claude`"),
        (Err(not_known), "tmux does not answer"),
    ] {
        let directory = TempDir::new().expect("a temporary directory");
        let root = directory.path().canonicalize().expect("a path");
        let project = root.join("kp");
        clone_with_a_worktree(&project, "platform");
        clone_with_a_worktree(&project, "docs");
        // The last one that is made.
        let hook = fails_to_check_out(&root, &project.join("platform"), ":");
        let served = Served::with_sessions(there, &root, &project).await;
        let branch = StartOn::New("fix/links".parse().expect("a branch"));

        let failed = served.client.start_workspace(links(branch)).await;

        let made = project.join("links/docs");
        let Err(StartWorkspaceError::NotFinished { reason, .. }) = failed.expect("answered") else {
            panic!("it stays as unfinished");
        };
        assert!(reason.contains(&made.display().to_string()), "{reason}");
        assert!(reason.contains(why), "{reason}");
        assert!(made.join(".git").exists());
        assert!(!project.join("links/platform").exists());
        fs::remove_file(&hook).expect("removed");
    }
}

#[tokio::test]
async fn the_directory_that_stays_under_a_session_is_named_also_when_no_worktree_was_made() {
    let not_known = core::ReadOccupantsError {
        reason: "tmux does not answer".to_owned(),
    };
    for (there, why) in [
        (Ok(BTreeSet::from([claude()])), "`claude`"),
        (Err(not_known), "tmux does not answer"),
    ] {
        let directory = TempDir::new().expect("a temporary directory");
        let root = directory.path().canonicalize().expect("a path");
        let project = root.join("kp");
        clone_with_a_worktree(&project, "platform");
        clone_with_a_worktree(&project, "docs");
        // The first one that is made.
        fails_to_check_out(&root, &project.join("docs"), ":");
        let served = Served::with_sessions(there, &root, &project).await;
        let branch = StartOn::New("fix/links".parse().expect("a branch"));

        let failed = served.client.start_workspace(links(branch)).await;

        let Err(StartWorkspaceError::NotStarted { reason }) = failed.expect("answered") else {
            panic!("no worktree of it is there");
        };
        let links = project.join("links");
        assert!(links.exists());
        let named = format!("The directory `{}` was not removed", links.display());
        assert!(reason.contains(&named), "{reason}");
        assert!(reason.contains(why), "{reason}");
    }
}

#[tokio::test]
async fn a_directory_that_never_was_is_not_named_when_the_sessions_are_not_known() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    clone_with_a_worktree(&project, "platform");
    clone_with_a_worktree(&project, "docs");
    // Git makes no branch over the lock of another git, and komrade makes the branch of the first worktree before any
    // directory.
    let heads = project.join("docs/.git/refs/heads/fix");
    fs::create_dir_all(&heads).expect("a directory");
    fs::write(heads.join("links.lock"), "").expect("written");
    let there = Err(core::ReadOccupantsError {
        reason: "tmux does not answer".to_owned(),
    });
    let served = Served::with_sessions(there, &root, &project).await;
    let branch = StartOn::New("fix/links".parse().expect("a branch"));

    let failed = served.client.start_workspace(links(branch)).await;

    let Err(StartWorkspaceError::NotStarted { reason }) = failed.expect("answered") else {
        panic!("nothing of it is there");
    };
    assert!(reason.contains("links.lock"), "{reason}");
    assert!(!project.join("links").exists());
    assert!(!reason.contains("was not removed"), "{reason}");
}

#[tokio::test]
async fn a_workspace_on_one_of_the_repositories_has_its_worktree_in_its_directory_and_goes_whole() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    clone_with_a_worktree(&project, "platform");
    clone_with_a_worktree(&project, "docs");
    let served = Served::over(&root, &project).await;
    let on_the_docs = StartWorkspace {
        repositories: vec!["github.com/acme/docs".parse().expect("a repository")],
        ..links(StartOn::New("fix/links".parse().expect("a branch")))
    };

    let started = served.client.start_workspace(on_the_docs).await;
    let is_checkout = project.join("links/docs/.git").exists();
    let removed = served.client.remove_workspace(RemoveWorkspace {
        workspace: "kp/links".parse().expect("an address"),
        consent: Consent::default(),
        caller: None,
    });
    let removed = removed.await.expect("answered");

    let made = started.expect("answered").expect("made");
    let worktrees: Vec<_> = made.worktrees.into_iter().map(|it| it.path).collect();
    assert_eq!(made.directory, Some(project.join("links")));
    assert_eq!(worktrees, [project.join("links/docs")]);
    assert!(is_checkout);
    assert!(removed.is_ok(), "{removed:?}");
    assert!(!project.join("links").exists());
}

#[tokio::test]
async fn what_lies_next_to_the_worktrees_of_a_workspace_stays_when_it_is_archived_or_removed() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    let platform = clone_with_a_worktree(&project, "platform");
    let docs = clone_with_a_worktree(&project, "docs");
    let served = Served::over(&root, &project).await;
    let client = &served.client;
    let started = client
        .start_workspace(links(StartOn::New("fix/links".parse().expect("a branch"))))
        .await;
    let started = started.expect("answered").expect("made");
    let (authz, links) = (project.join("authz"), project.join("links"));
    for above in [&authz, &links] {
        fs::write(above.join("notes"), "of the agent").expect("written");
        let spike = above.join("spike");
        fs::create_dir(&spike).expect("a directory");
        git(&spike, &["init", "--quiet"]);
        fs::write(spike.join("mine"), "not committed").expect("written");
    }
    let is_kept = |above: &Path| {
        let read = |name: &str| fs::read_to_string(above.join(name)).ok();
        assert_eq!(read("notes").as_deref(), Some("of the agent"));
        assert_eq!(read("spike/mine").as_deref(), Some("not committed"));
        assert!(above.join("spike/.git").exists());
    };
    fs::write(docs.join("mine"), "not committed").expect("written");

    let refused = remove(client, &[], &[]).await;
    let removed = remove(client, &[], &[&docs]).await;
    let archived = client
        .archive_workspace(ArchiveWorkspace {
            workspace: started.address.clone(),
            consent: Consent::default(),
            caller: None,
        })
        .await
        .expect("answered");
    is_kept(&links);
    let again = |name: Option<&str>| {
        let other = StartOn::New("fix/other".parse().expect("a branch"));
        client.start_workspace(StartWorkspace {
            name: name.map(|it| it.parse().expect("a name")),
            prompt: "links".into(),
            ..self::links(other)
        })
    };
    let under_its_name = again(Some("links")).await.expect("answered");
    let archived_goes = client
        .remove_workspace(RemoveWorkspace {
            workspace: started.address.clone(),
            consent: Consent::default(),
            caller: None,
        })
        .await
        .expect("answered");

    assert_eq!(needed(refused), (vec![docs.clone()], vec![]));
    let under_the_removed_one = again(Some("links")).await.expect("answered");
    let stays = |ended: Result<Ended, EndWorkspaceError>| ended.expect("ended").left;
    let with_both = |path: &Path| {
        Some(komrade_workspaces_client::LeftBehind {
            path: path.into(),
            reason: "it holds `notes` and `spike`".into(),
        })
    };
    assert_eq!(stays(removed), with_both(&authz));
    assert_eq!(stays(archived), with_both(&links));
    assert_eq!(stays(archived_goes), with_both(&links));
    for refused in [under_its_name, under_the_removed_one] {
        let workspace = started.address.clone();
        assert_eq!(refused, Err(StartWorkspaceError::NameTaken { workspace }));
    }
    assert!(!platform.exists() && !docs.exists());
    assert_eq!(started.worktrees.len(), 2);
    for worktree in &started.worktrees {
        assert!(!worktree.path.exists(), "{worktree:?}");
    }
    is_kept(&authz);
    is_kept(&links);
}

#[tokio::test]
async fn a_start_leaves_a_directory_alone_that_holds_something_else_and_names_it() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    let platform = project.join("platform");
    clone_with_a_worktree(&project, "platform");
    clone_with_a_worktree(&project, "docs");
    // It comes while the last worktree is made, next to it.
    let hook = fails_to_check_out(&root, &platform, "printf mine > ../notes");
    let served = Served::over(&root, &project).await;
    let start = |name: Option<&str>| {
        served.client.start_workspace(StartWorkspace {
            name: name.map(|it| it.parse().expect("a name")),
            ..links(StartOn::New("fix/links".parse().expect("a branch")))
        })
    };
    let there = || {
        let entries = fs::read_dir(project.join("links")).expect("a directory");
        let names = entries.map(|entry| entry.expect("read").file_name());
        let notes = fs::read_to_string(project.join("links/notes")).expect("read");
        (names.collect::<Vec<_>>(), notes)
    };
    let notes_alone = (vec!["notes".into()], "mine".to_owned());

    let failed = start(None).await.expect("answered");
    let after_the_failed_one = there();
    fs::remove_file(&hook).expect("removed");
    let refused = start(Some("links")).await.expect("answered");
    let made = start(None).await.expect("answered").expect("made");

    let Err(StartWorkspaceError::NotStarted { reason }) = failed else {
        panic!("no worktree of it is there: {failed:?}");
    };
    assert_eq!(after_the_failed_one, notes_alone);
    let path = project.join("links");
    let named = format!(
        "The directory `{}` was not removed, because it holds `notes`",
        path.display()
    );
    assert!(reason.ends_with(&named), "{reason}");
    assert_eq!(refused, Err(StartWorkspaceError::PathTaken { path }));
    assert_eq!(made.address.to_string(), "kp/links-2");
    assert_eq!(there(), notes_alone);
}

#[tokio::test]
async fn a_branch_that_is_checked_out_outside_the_project_is_proposed_as_that() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    clone_with_a_worktree(&project, "platform");
    clone_with_a_worktree(&project, "docs");
    let away = root.join("away");
    let (docs, path) = (project.join("docs"), away.to_str().expect("text"));
    git(
        &docs,
        &["worktree", "add", "--quiet", "-b", "fix/links", path],
    );
    git(&project.join("platform"), &["branch", "fix/links"]);
    let served = Served::over(&root, &project).await;
    let branch = || "fix/links".parse().expect("a branch");

    let proposed = served.client.propose_workspace(ProposeWorkspace {
        project: "kp".parse().expect("a project name"),
        folders: vec![],
        input: "fix/links".into(),
        name: None,
        branch: None,
        repositories: vec![],
        base: None,
        ask: AskForge::IfOn,
    });
    let proposed = proposed.await.expect("answered").expect("proposed");
    let on_it = links(StartOn::Existing(branch()));
    let started = served
        .client
        .start_workspace(on_it)
        .await
        .expect("answered");

    assert_eq!(
        proposed.proposals[0],
        Proposal::CheckedOutAt {
            branch: branch(),
            path: away.clone(),
        }
    );
    let checked_out = StartWorkspaceError::CheckedOut {
        branch: branch(),
        path: away,
    };
    assert_eq!(started, Err(checked_out));
    assert!(!project.join("links").exists());
}

/// The project `kp` with `kp/authz` on the platform, in whose worktree is a file of mine, and with a clone of the docs.
struct OnThePlatform {
    root: PathBuf,
    project: PathBuf,
    docs: PathBuf,
    mine: PathBuf,
    _directory: TempDir,
}

impl OnThePlatform {
    fn new() -> Self {
        let directory = TempDir::new().expect("a temporary directory");
        let root = directory.path().canonicalize().expect("a path");
        let project = root.join("kp");
        let mine = clone_with_a_worktree(&project, "platform").join("mine");
        fs::write(&mine, "mine").expect("written");
        Self {
            docs: clone_in(&project, "docs"),
            root,
            project,
            mine,
            _directory: directory,
        }
    }

    async fn served(&self) -> Served {
        Served::with(authz_on(&["platform"]), &self.root, &self.project).await
    }

    /// Where the worktree of `name` goes.
    fn joins_at(&self, name: &str) -> PathBuf {
        self.project.join("authz").join(name)
    }

    /// That what was in the workspace is as it was.
    fn is_untouched(&self) {
        assert_eq!(fs::read_to_string(&self.mine).expect("mine"), "mine");
        let platform = self.mine.parent().expect("a worktree");
        assert_eq!(on_branch(platform), "feat/authz");
    }
}

/// The branch that is checked out at `worktree`.
fn on_branch(worktree: &Path) -> String {
    let branch = git_says(worktree, &["symbolic-ref", "--short", "HEAD"]);
    branch.trim().to_owned()
}

fn head(at: &Path, of: &str) -> String {
    git_says(at, &["rev-parse", of])
}

async fn add(served: &Served, name: &str) -> Result<Workspace, AddRepositoryError> {
    let added = served.client.add_repository(AddRepository {
        workspace: authz().into_parts().address,
        repository: format!("github.com/acme/{name}")
            .parse()
            .expect("a repository"),
    });
    added.await.expect("answered")
}

/// The one workspace of the project.
async fn workspace(served: &Served) -> Workspace {
    let tree = served.client.tree().await.expect("the tree");
    let mut workspaces = tree.projects[0].contents.workspaces.iter();
    workspaces.next().cloned().expect("the workspace")
}

fn names(repositories: &[Repository]) -> Vec<&str> {
    repositories.iter().map(|it| it.name()).collect()
}

#[tokio::test]
async fn a_repository_that_joins_has_its_worktree_next_to_the_others_on_a_new_branch() {
    let machine = OnThePlatform::new();
    let served = machine.served().await;
    let before = workspace(&served).await;

    let added = add(&served, "docs").await.expect("added");

    let docs = machine.joins_at("docs");
    assert_eq!(names(&before.can_join), ["docs", "widgets"]);
    assert_eq!(names(&added.can_join), ["widgets"]);
    assert_eq!(added.worktrees.len(), 2);
    assert_eq!(added.unfinished, None);
    assert_eq!(on_branch(&docs), "feat/authz");
    assert_eq!(head(&docs, "HEAD"), head(&machine.docs, "main"));
    machine.is_untouched();
}

#[tokio::test]
async fn a_branch_that_the_repository_has_is_checked_out_as_it_is() {
    let machine = OnThePlatform::new();
    git(&machine.docs, &["switch", "--quiet", "-c", "feat/authz"]);
    git(
        &machine.docs,
        &["commit", "--quiet", "--allow-empty", "-m", "of the branch"],
    );
    git(&machine.docs, &["switch", "--quiet", "main"]);
    let before = head(&machine.docs, "feat/authz");
    let served = machine.served().await;

    add(&served, "docs").await.expect("added");

    let docs = machine.joins_at("docs");
    assert_eq!(on_branch(&docs), "feat/authz");
    assert_eq!(head(&docs, "HEAD"), before);
    assert_ne!(before, head(&machine.docs, "main"));
    machine.is_untouched();
}

#[tokio::test]
async fn a_branch_that_is_checked_out_elsewhere_is_refused_and_nothing_is_made() {
    let machine = OnThePlatform::new();
    let away = machine.root.join("away");
    let path = away.to_str().expect("text");
    git(
        &machine.docs,
        &["worktree", "add", "--quiet", "-b", "feat/authz", path],
    );
    let served = machine.served().await;

    let refused = add(&served, "docs").await;

    let checked_out = AddRepositoryError::CheckedOutAt {
        branch: "feat/authz".parse().expect("a branch"),
        path: away.clone(),
    };
    assert_eq!(refused, Err(checked_out));
    assert!(!machine.joins_at("docs").exists());
    assert_eq!(on_branch(&away), "feat/authz");
    assert_eq!(workspace(&served).await.repositories.len(), 1);
    machine.is_untouched();
}

#[tokio::test]
async fn what_is_in_the_place_of_the_new_worktree_stays_as_it_is() {
    let machine = OnThePlatform::new();
    let docs = machine.joins_at("docs");
    fs::create_dir_all(&docs).expect("a directory");
    fs::write(docs.join("notes"), "also mine").expect("written");
    let refs = git_says(&machine.docs, &["for-each-ref"]);
    let served = machine.served().await;

    let refused = add(&served, "docs").await;

    let taken = AddRepositoryError::PathTaken { path: docs.clone() };
    assert_eq!(refused, Err(taken));
    let notes = fs::read_to_string(docs.join("notes")).expect("the notes");
    assert_eq!(notes, "also mine");
    assert_eq!(git_says(&machine.docs, &["for-each-ref"]), refs);
    assert_eq!(workspace(&served).await.repositories.len(), 1);
    machine.is_untouched();
}

#[tokio::test]
async fn a_repository_that_the_machine_lacks_is_cloned_first() {
    let machine = OnThePlatform::new();
    let on_the_forge = clone_in(&machine.root.join("forge"), "widgets");
    let served = machine.served().await;

    let added = add(&served, "widgets").await.expect("added");

    let widgets = machine.joins_at("widgets");
    assert!(machine.project.join("widgets/.git").is_dir(), "the clone");
    assert_eq!(on_branch(&widgets), "feat/authz");
    assert_eq!(head(&widgets, "HEAD"), head(&on_the_forge, "main"));
    assert_eq!(names(&added.can_join), ["docs"]);
    machine.is_untouched();
}

#[tokio::test]
async fn two_that_are_added_at_once_both_join_and_one_that_is_added_twice_joins_once() {
    let machine = OnThePlatform::new();
    clone_in(&machine.root.join("forge"), "widgets");
    let served = machine.served().await;

    let (docs, first, second) = tokio::join!(
        add(&served, "docs"),
        add(&served, "widgets"),
        add(&served, "widgets"),
    );

    assert!(docs.is_ok(), "{docs:?}");
    let (joined, refused): (Vec<_>, Vec<_>) = [first, second].into_iter().partition(Result::is_ok);
    assert_eq!(joined.len(), 1, "{refused:?}");
    assert!(
        matches!(
            refused.as_slice(),
            [Err(AddRepositoryError::HasRepository { .. })]
        ),
        "{refused:?}"
    );
    let workspace = workspace(&served).await;
    assert_eq!(workspace.worktrees.len(), 3);
    assert_eq!(workspace.unfinished, None);
    for name in ["docs", "widgets"] {
        assert_eq!(on_branch(&machine.joins_at(name)), "feat/authz");
    }
    machine.is_untouched();
}

#[tokio::test]
async fn a_worktree_that_git_fails_to_make_leaves_nothing_and_the_next_try_makes_it() {
    let machine = OnThePlatform::new();
    let hook = fails_to_check_out(&machine.root, &machine.docs, ":");
    let refs = git_says(&machine.docs, &["for-each-ref"]);
    let served = machine.served().await;

    let failed = add(&served, "docs").await;
    let after = git_says(&machine.docs, &["for-each-ref"]);
    let is_there = machine.joins_at("docs").exists();
    let kept = workspace(&served).await;
    machine.is_untouched();
    fs::remove_file(&hook).expect("removed");
    let added = add(&served, "docs").await;

    assert!(
        matches!(failed, Err(AddRepositoryError::NotStarted { .. })),
        "{failed:?}"
    );
    assert_eq!(after, refs);
    assert!(!is_there);
    assert_eq!((kept.repositories.len(), kept.unfinished), (1, None));
    assert_eq!(added.expect("added").worktrees.len(), 2);
}

/// `kp/authz` as a daemon kept it that ended while the docs joined it.
fn while_the_docs_join() -> core::Workspace {
    changed(authz(), |it| {
        it.unfinished = Some(core::Unfinished::Adding {
            repository: "github.com/acme/docs".parse().expect("a repository"),
        })
    })
}

/// The workspace once the daemon that started finished it, or said why it could not.
async fn finished(served: &Served) -> Workspace {
    let is_settled = async {
        loop {
            let workspace = workspace(served).await;
            let unfinished = workspace.unfinished.as_ref();
            if unfinished.is_none_or(|it| it.reason.is_some()) {
                return workspace;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(LONG_ENOUGH, is_settled)
        .await
        .expect("it was not finished")
}

#[tokio::test]
async fn the_next_daemon_goes_on_with_a_repository_whether_its_worktree_was_made_or_not() {
    for made in [false, true] {
        let machine = OnThePlatform::new();
        let docs = machine.joins_at("docs");
        if made {
            let path = docs.to_str().expect("text");
            git(
                &machine.docs,
                &["worktree", "add", "--quiet", "-b", "feat/authz", path],
            );
            fs::write(docs.join("notes"), "since then").expect("written");
        }

        let served = Served::with(while_the_docs_join(), &machine.root, &machine.project).await;
        let workspace = finished(&served).await;

        assert_eq!(workspace.unfinished, None);
        assert_eq!(workspace.worktrees.len(), 2);
        assert_eq!(on_branch(&docs), "feat/authz");
        assert_eq!(docs.join("notes").exists(), made);
        machine.is_untouched();
    }
}

#[tokio::test]
async fn what_came_in_the_place_of_a_repository_that_was_cut_off_stays_and_is_said() {
    let machine = OnThePlatform::new();
    let docs = machine.joins_at("docs");
    fs::create_dir_all(&docs).expect("a directory");
    fs::write(docs.join("notes"), "also mine").expect("written");

    let served = Served::with(while_the_docs_join(), &machine.root, &machine.project).await;
    let stays = finished(&served).await;
    let again = add(&served, "docs").await;
    let notes = fs::read_to_string(docs.join("notes")).expect("the notes");
    fs::remove_dir_all(&docs).expect("removed");
    let added = add(&served, "docs").await;

    let reason = stays.unfinished.and_then(|it| it.reason);
    assert!(
        reason.is_some_and(|reason| reason.contains("there is something at")),
        "it says why"
    );
    assert_eq!(names(&stays.can_join), ["docs"], "to go on with it");
    let taken = AddRepositoryError::PathTaken { path: docs };
    assert_eq!(again, Err(taken));
    assert_eq!(notes, "also mine");
    assert_eq!(added.expect("added").unfinished, None);
    machine.is_untouched();
}

#[tokio::test]
async fn a_worktree_that_lost_its_git_goes_from_the_list_once_i_agree_and_every_file_stays() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    let platform = clone_with_a_worktree(&project, "platform");
    let docs = clone_with_a_worktree(&project, "docs");
    fs::create_dir(platform.join("empty")).expect("a directory");
    fs::write(platform.join("mine"), "of the platform").expect("written");
    fs::write(docs.join("mine"), "of the docs").expect("written");
    fs::remove_file(platform.join(".git")).expect("removed");
    let served = Served::over(&root, &project).await;
    let client = &served.client;

    let told = remove(client, &[], &[]).await;
    let Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) = &told else {
        panic!("it asks first: {told:?}");
    };
    let without_the_docs = remove(client, &[&platform], &[]).await;
    let is_whole = docs.join("mine").exists() && docs.join(".git").exists();
    let agreed = client.remove_workspace(RemoveWorkspace {
        workspace: authz().into_parts().address,
        consent: to_give_up.consent(),
        caller: None,
    });
    let ended = agreed.await.expect("answered");

    assert!(
        matches!(
            without_the_docs,
            Err(EndWorkspaceError::ConsentNeeded { .. })
        ),
        "{without_the_docs:?}"
    );
    assert!(is_whole);
    assert_eq!(to_give_up.without_git, [platform.as_path()]);
    assert_eq!(ended.expect("removed").files_at, [platform.as_path()]);
    let mine = fs::read_to_string(platform.join("mine"));
    assert_eq!(mine.expect("it stays"), "of the platform");
    assert!(platform.join("empty").is_dir());
    assert!(!docs.exists());
    let after = client.tree().await.expect("the tree");
    assert_eq!(after.projects[0].contents.workspaces, []);
}

/// The workspace whose worktree is at `below` the directory of the project, in another worktree that ignores it. It
/// holds the file that is returned, and lost its `.git`.
fn a_folder_in(project: &Path, below: &str) -> (core::Workspace, PathBuf) {
    let docs = clone_in(project, "docs");
    let inner = project.join(below);
    let path = inner.to_str().expect("text");
    git(
        &docs,
        &["worktree", "add", "--quiet", "-b", "fix/inner", path],
    );
    ignores_inner(inner.parent().expect("a directory"));
    let mine = inner.join("mine");
    fs::write(&mine, "nowhere else").expect("written");
    fs::remove_file(inner.join(".git")).expect("removed");
    let workspace = a_workspace(&format!("kp/{below}"), |it| {
        it.repositories = vec![core::WorkspaceRepository {
            repository: "github.com/acme/docs".parse().expect("a repository"),
            branches: vec!["fix/inner".parse().expect("a branch")],
            base: None,
        }];
    });
    (workspace, mine)
}

fn ignores_inner(around: &Path) {
    let git_directory = git_says(around, &["rev-parse", "--git-common-dir"]);
    let exclude = around.join(git_directory.trim()).join("info/exclude");
    fs::create_dir_all(exclude.parent().expect("a directory")).expect("a directory");
    fs::write(exclude, "/inner\n").expect("written");
}

/// What is left of a workspace in the worktree around it.
#[derive(Debug, Clone, Copy)]
enum Inner {
    /// Its worktree, without a `.git`.
    Worktree,
    /// A file next to where its worktrees were.
    Beside,
    /// The same of one that was archived.
    BesideArchived,
}

/// What is left of the workspace at `below`, whose last name is `inner`, and the file in it that is nowhere else.
fn left_in(project: &Path, below: &str, left: Inner) -> (core::Workspace, PathBuf) {
    if let Inner::Worktree = left {
        return a_folder_in(project, below);
    }
    let inner = project.join(below);
    fs::create_dir(&inner).expect("a directory");
    ignores_inner(inner.parent().expect("a directory"));
    let mine = inner.join("notes");
    fs::write(&mine, "nowhere else").expect("written");
    let workspace = a_workspace(&format!("kp/{below}"), |it| {
        it.layout = core::Layout::HoldsWorktrees;
        it.repositories = vec![core::WorkspaceRepository {
            repository: "github.com/acme/docs".parse().expect("a repository"),
            branches: vec!["fix/inner".parse().expect("a branch")],
            base: None,
        }];
        if let Inner::BesideArchived = left {
            it.archived_at = Some(chrono::Utc::now());
            it.metadata.finalizers.clear();
        }
    });
    (workspace, mine)
}

const LEFT: [Inner; 3] = [Inner::Worktree, Inner::Beside, Inner::BesideArchived];

/// The folders that `to_give_up` names, each with its workspace.
fn folders(to_give_up: &ToGiveUp) -> Vec<(PathBuf, String)> {
    let folders = to_give_up.nested.iter().map(|it| match &it.work {
        NestedWork::Folder { folder_of } => (it.path.clone(), folder_of.to_string()),
        other => panic!("no folder of a workspace: {other:?}"),
    });
    folders.collect()
}

#[tokio::test]
async fn a_folder_of_another_workspace_goes_with_the_one_around_it_only_when_i_agree() {
    for left in LEFT {
        let directory = TempDir::new().expect("a temporary directory");
        let root = directory.path().canonicalize().expect("a path");
        let project = root.join("kp");
        let platform = clone_with_a_worktree(&project, "platform");
        let (inner, mine) = left_in(&project, "authz/platform/inner", left);
        let kept = vec![authz_on(&["platform"]), inner];
        let nobody = Ok(BTreeSet::new());
        let served = Served::start(kept, BTreeSet::new(), nobody, &root, &project).await;

        let told = remove(&served.client, &[], &[]).await;
        let Err(EndWorkspaceError::ConsentNeeded { to_give_up, .. }) = told else {
            panic!("{left:?}: it asks first: {told:?}");
        };
        let is_there = mine.exists();
        let agreed = [platform.join("inner")];
        let ended = remove(&served.client, &[], &[&agreed[0]]).await;

        let inner = "kp/authz/platform/inner".to_owned();
        assert_eq!(folders(&to_give_up), [(platform.join("inner"), inner)]);
        assert_eq!(to_give_up.consent().lose_work, BTreeSet::from(agreed));
        assert!(is_there, "{left:?}");
        assert!(ended.is_ok(), "{ended:?}");
        assert!(!platform.exists());
    }
}

#[tokio::test]
async fn a_place_of_another_workspace_that_is_long_gone_stops_no_end() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    let platform = clone_with_a_worktree(&project, "platform");
    let (inner, _) = a_folder_in(&project, "authz/platform/inner");
    fs::remove_dir_all(platform.join("inner")).expect("removed");
    let kept = vec![authz_on(&["platform"]), inner];
    let nobody = Ok(BTreeSet::new());
    let served = Served::start(kept, BTreeSet::new(), nobody, &root, &project).await;

    let ended = remove(&served.client, &[], &[]).await;

    assert!(ended.is_ok(), "{ended:?}");
    assert!(!platform.exists());
}

/// What is removed that is no workspace.
#[derive(Debug, Clone, Copy)]
enum Discovered {
    Worktree,
    Clone,
}

#[tokio::test]
async fn a_folder_of_a_workspace_goes_with_a_worktree_or_a_clone_around_it_only_when_i_agree() {
    let both = [Discovered::Worktree, Discovered::Clone];
    for (what, left) in both.iter().flat_map(|what| LEFT.map(|left| (*what, left))) {
        let directory = TempDir::new().expect("a temporary directory");
        let root = directory.path().canonicalize().expect("a path");
        let project = root.join("kp");
        let platform = clone_in(&project, "platform");
        let around = match what {
            Discovered::Clone => platform.clone(),
            Discovered::Worktree => {
                let spare = project.join("spare");
                let path = spare.to_str().expect("text");
                git(&platform, &["worktree", "add", "--quiet", "--detach", path]);
                spare
            }
        };
        let name = around.file_name().and_then(|it| it.to_str());
        let below = format!("{}/inner", name.expect("a name"));
        let (inner, mine) = left_in(&project, &below, left);
        let nobody = Ok(BTreeSet::new());
        let kept = vec![inner];
        let served = Served::start(kept, BTreeSet::new(), nobody, &root, &project).await;
        let remove = async |lose_work: BTreeSet<PathBuf>| {
            let (path, end_sessions) = (around.clone(), BTreeSet::new());
            let removed = match what {
                Discovered::Worktree => {
                    let remove = RemoveWorktree {
                        path,
                        lose_work,
                        end_sessions,
                    };
                    served.client.remove_worktree(remove).await
                }
                Discovered::Clone => {
                    let remove = RemoveClone {
                        path,
                        lose_work,
                        end_sessions,
                    };
                    served.client.remove_clone(remove).await
                }
            };
            removed.expect("answered")
        };

        let told = remove(BTreeSet::new()).await;
        let Err(RemoveWorktreeRefused::ConsentNeeded { to_give_up, .. }) = told else {
            panic!("{what:?}, {left:?}: it asks first: {told:?}");
        };
        let is_there = mine.exists();
        let agreed = remove(to_give_up.consent().lose_work).await;

        assert_eq!(
            folders(&to_give_up),
            [(around.join("inner"), format!("kp/{below}"))]
        );
        assert!(is_there, "{what:?}");
        assert!(agreed.is_ok(), "{what:?}: {agreed:?}");
        assert!(!around.exists(), "{what:?}");
    }
}

#[tokio::test]
async fn a_place_of_a_workspace_that_is_long_gone_does_not_keep_a_worktree_around_it() {
    let directory = TempDir::new().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("a path");
    let project = root.join("kp");
    let platform = clone_in(&project, "platform");
    let spare = project.join("spare");
    let path = spare.to_str().expect("text");
    git(&platform, &["worktree", "add", "--quiet", "--detach", path]);
    let (inner, _) = a_folder_in(&project, "spare/inner");
    fs::remove_dir_all(spare.join("inner")).expect("removed");
    let nobody = Ok(BTreeSet::new());
    let served = Served::start(vec![inner], BTreeSet::new(), nobody, &root, &project).await;

    let remove = RemoveWorktree {
        path: spare.clone(),
        lose_work: BTreeSet::new(),
        end_sessions: BTreeSet::new(),
    };
    let removed = served.client.remove_worktree(remove).await;

    let removed = removed.expect("answered");
    assert!(removed.is_ok(), "{removed:?}");
    assert!(!spare.exists());
}
