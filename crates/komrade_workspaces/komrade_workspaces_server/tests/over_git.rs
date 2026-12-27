//! Workspaces that end over worktrees that git made, in repositories in a temporary directory, asked for through their
//! client.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::slice;
use std::time::Duration;

use komrade_control_api::RunId;
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_kernel::{MachineName, SessionId, WorkspaceAddress};
use komrade_workspaces::{
    self as core, BranchNaming, EnrollError, HubProject, MemoryOutside, MemoryWorkspaceStores,
    Occupants, Premises, VacateError, WorkspaceDir, WorkspaceStore, WorkspaceStores,
};
use komrade_workspaces_client::{
    ArchiveWorkspace, Consent, EndWorkspaceError, Ended, Placement, ProjectStatus, Proposal,
    ProposeWorkspace, RemoveWorkspace, StartOn, StartWorkspace, StartWorkspaceError,
    WorkspacesClient,
};
use komrade_workspaces_git::GitCheckouts;
use komrade_workspaces_server::{WorkspacesContext, WorkspacesEvents, WorkspacesServer};
use tempfile::TempDir;
use tokio::net::UnixListener;

/// After this a test fails, instead of waiting for good.
const LONG_ENOUGH: Duration = Duration::from_secs(30);

struct Parts(MemoryWorkspaceStores);

impl WorkspacesContext for Parts {
    type Stores = MemoryWorkspaceStores;
    type Checkouts = GitCheckouts;

    fn stores(&self) -> &MemoryWorkspaceStores {
        &self.0
    }

    fn checkouts(&self) -> &GitCheckouts {
        &GitCheckouts
    }

    fn branch_naming(&self) -> BranchNaming {
        BranchNaming::default()
    }

    fn search_every(&self) -> Duration {
        Duration::from_hours(1)
    }
}

/// Nothing runs in any workspace.
struct Nobody;

impl Occupants for Nobody {
    async fn enroll(&self, _: &WorkspaceAddress, _: &Path) -> Result<(), EnrollError> {
        Ok(())
    }

    async fn vacate(
        &self,
        _: &WorkspaceAddress,
        _: &Premises,
        _: Option<&komrade_workspaces::Caller>,
    ) -> Result<(), VacateError> {
        Ok(())
    }

    async fn within(&self, _: &Path) -> Result<BTreeSet<core::Occupant>, core::ReadOccupantsError> {
        Ok(BTreeSet::new())
    }

    async fn end(&self, _: &Path, _: &BTreeSet<SessionId>) -> Result<(), VacateError> {
        Ok(())
    }
}

impl core::Merges for Nobody {
    async fn merged_at(&self, _: &core::BranchAt) -> core::MergedAt {
        core::MergedAt::NoForge
    }
}

fn git(directory: &Path, args: &[&str]) {
    git_says(directory, args);
}

fn git_says(directory: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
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

/// The clone of `github.com/acme/<name>` in `project`, with nothing that is on no remote, and its worktree on
/// `feat/authz` in the directory of the workspace `authz`.
fn clone_with_a_worktree(project: &Path, name: &str) -> PathBuf {
    let (clone, worktree) = (project.join(name), project.join("authz").join(name));
    fs::create_dir_all(&clone).expect("a directory");
    git(&clone, &["init", "--quiet", "--initial-branch", "main"]);
    git(
        &clone,
        &["commit", "--quiet", "--allow-empty", "-m", "first"],
    );
    let origin = format!("git@github.com:acme/{name}.git");
    git(&clone, &["remote", "add", "origin", &origin]);
    git(&clone, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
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
    let repositories = ["platform", "docs"].map(|name| core::WorkspaceRepository {
        repository: format!("github.com/acme/{name}")
            .parse()
            .expect("a repository"),
        branches: vec!["feat/authz".parse().expect("a branch")],
        base: None,
    });
    core::Workspace {
        metadata: core::Workspace::with_worktrees(),
        address: "kp/authz".parse().expect("an address"),
        machine: laptop(),
        directory: WorkspaceDir::new(Path::new("authz")).expect("a directory"),
        layout: core::Layout::HoldsWorktrees,
        title: "authz".into(),
        prompt: None,
        placement: core::Placement::Anywhere,
        parent: None,
        first_session: None,
        repositories: repositories.into(),
        archived_at: None,
        unfinished: None,
    }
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
    };
    let workspace = authz().address;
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
        let stores = MemoryWorkspaceStores::default();
        stores.workspaces().save(&authz()).await.expect("kept");
        let hub = HubProject {
            name: "kp".parse().expect("a project name"),
            aliases: BTreeSet::new(),
            directory: Some(project.to_path_buf()),
            repositories: BTreeSet::new(),
            default_repositories: BTreeSet::new(),
        };
        let run = RunId::from_random_bits(7);
        let (workspaces, events) = WorkspacesServer::start(
            Parts(stores),
            Nobody,
            Nobody,
            MemoryOutside::default(),
            laptop(),
            vec![hub],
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
        first_session: None,
    }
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
    let (before, hooks) = (refs(), root.join("hooks"));
    fs::create_dir_all(&hooks).expect("a directory");
    // The last one that is made fails, once git made its branch and its files.
    let platform = &clones[1];
    git(
        platform,
        &["config", "core.hooksPath", hooks.to_str().expect("text")],
    );
    let hook = hooks.join("post-checkout");
    // A process that another test starts would have a file that is open here for a moment, and Linux runs no program that
    // is open for writing. So another process writes it.
    let write = "printf '#!/bin/sh\\nexit 3\\n' > \"$1\" && chmod 755 \"$1\"";
    let written = Command::new("sh")
        .args(["-c", write, "sh"])
        .arg(&hook)
        .status()
        .expect("sh runs");
    assert!(written.success(), "the hook was not written");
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

    assert!(
        matches!(failed, Err(StartWorkspaceError::NotStarted { .. })),
        "{failed:?}"
    );
    assert_eq!(after, before);
    assert!(!is_there);
    assert_eq!(tree.projects[0].contents.workspaces.len(), 1);
    let made = made.expect("made");
    assert_eq!(made.address.to_string(), "kp/links");
    assert_eq!(made.worktrees.len(), 2);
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
    let archived_goes = client
        .remove_workspace(RemoveWorkspace {
            workspace: started.address,
            consent: Consent::default(),
            caller: None,
        })
        .await
        .expect("answered");

    assert_eq!(needed(refused), (vec![docs.clone()], vec![]));
    assert!(removed.is_ok(), "{removed:?}");
    assert!(archived.is_ok(), "{archived:?}");
    assert!(archived_goes.is_ok(), "{archived_goes:?}");
    assert!(!platform.exists() && !docs.exists());
    assert_eq!(started.worktrees.len(), 2);
    for worktree in &started.worktrees {
        assert!(!worktree.path.exists(), "{worktree:?}");
    }
    is_kept(&authz);
    is_kept(&links);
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
