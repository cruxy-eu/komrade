//! The worktrees of a machine, over repositories in a temporary directory.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{self, Permissions};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use komrade_git::write_program;
use komrade_kernel::BranchName;
use komrade_workspaces::{
    AtPath, BranchOfMade, BranchStart, BuildDirectory, Checkouts, Cleaned, CloneToRemove,
    FoundBareClone, FoundWorktree, HeadAt, IfWorkIsLost, MadeWorktree, MakeCloneError,
    MakeWorktreeError, Nested, NestedNotKnown, ReadWorktreeError, RemoveWorktreeError, Standing,
    TakeBackError, Taken, WorkAt, WorkToLose, WorktreeIndex, WorktreeKind, WorktreeToMake,
    WorktreeToRemove,
};
use komrade_workspaces_git::GitCheckouts;
use rustix::process::{Pid, Signal, kill_process_group};
use tempfile::TempDir;

/// A project's directory with the clone `main` in it, whose `origin` is a repository next to it.
struct Machine {
    project: PathBuf,
    origin: PathBuf,
    _directory: TempDir,
}

impl Machine {
    fn new() -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let root = directory.path().canonicalize().expect("a path");
        let (origin, project) = (root.join("origin"), root.join("kp"));
        fs::create_dir_all(&origin).expect("a directory");
        fs::create_dir_all(&project).expect("a directory");
        git(&origin, &["init", "--quiet", "--initial-branch", "main"]);
        commit(&origin, "first");
        git(&project, &["clone", "--quiet", "../origin", "main"]);
        Self {
            project,
            origin,
            _directory: directory,
        }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.project.join(path)
    }

    fn worktree(&self, path: &str, branch: &str, start: BranchStart) -> WorktreeToMake {
        WorktreeToMake {
            clone: self.at("main"),
            path: self.at(path),
            branch: branch.parse().expect("a branch"),
            start,
            at_path: AtPath::Nothing,
        }
    }

    /// Makes the worktree at `path` on the new branch `branch`.
    async fn make(&self, path: &str, branch: &str) -> PathBuf {
        let worktree = self.worktree(path, branch, BranchStart::DefaultBranch);
        GitCheckouts.make(&worktree).await.expect("made");
        worktree.path
    }
}

fn git(directory: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        // Its upkeep would go on in the background, in a directory that the test removes.
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn commit(directory: &Path, message: &str) {
    git(
        directory,
        &["commit", "--quiet", "--allow-empty", "-m", message],
    );
}

fn head(directory: &Path) -> String {
    git(directory, &["rev-parse", "HEAD"])
}

#[tokio::test]
async fn every_worktree_in_a_directory_is_found_with_its_repository_and_its_branch() {
    let machine = Machine::new();
    let origin = "git@github.com:acme/platform.git";
    git(
        &machine.at("main"),
        &["remote", "set-url", "origin", origin],
    );
    machine.make("0.19/authz", "feat/authz").await;
    let detached = machine.make("detached", "feat/detached").await;
    git(&detached, &["switch", "--quiet", "--detach"]);
    machine.make(".hidden/away", "feat/away").await;
    fs::create_dir_all(machine.at("notes")).expect("a directory");
    git(&machine.at("notes"), &["init", "--quiet", "-b", "draft"]);
    git(&machine.project, &["init", "--quiet", "--bare", "bare.git"]);
    let bare = machine.at("bare.git");
    let found = GitCheckouts.find(&machine.project, &[]).await;
    let names_no_repository = FoundBareClone {
        path: bare.clone(),
        origin: None,
    };
    assert_eq!(found.bare_clones, [names_no_repository]);
    git(&bare, &["remote", "add", "origin", origin]);

    let found = GitCheckouts.find(&machine.project, &[]).await;

    let worktree = |path: &str, origin: Option<&str>, branch: Option<&str>| FoundWorktree {
        path: machine.at(path),
        origin: origin.map(|text| text.parse().expect("a URL")),
        branch: branch.map(|text| text.parse().expect("a branch")),
        kind: match path {
            "main" | "notes" => WorktreeKind::Clone,
            _ => WorktreeKind::Linked,
        },
    };
    let platform = Some(origin);
    assert_eq!(
        found.bare_clones,
        [FoundBareClone {
            path: bare,
            origin: Some(origin.parse().expect("a URL")),
        }]
    );
    assert_eq!(
        found.worktrees,
        [
            worktree("0.19/authz", platform, Some("feat/authz")),
            worktree("detached", platform, None),
            worktree("main", platform, Some("main")),
            worktree("notes", None, Some("draft")),
        ]
    );
}

#[tokio::test]
async fn a_worktree_whose_rebase_stops_is_still_on_its_branch() {
    let machine = Machine::new();
    let path = machine.make("login", "fix/login").await;
    for (directory, text) in [(&machine.at("main"), "theirs"), (&path, "mine")] {
        fs::write(directory.join("notes"), text).expect("written");
        git(directory, &["add", "notes"]);
        commit(directory, text);
    }
    let stopped = Command::new("git")
        .arg("-C")
        .arg(&path)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(["rebase", "main"])
        .output()
        .expect("git runs");
    assert!(!stopped.status.success(), "both wrote the same file");
    let its_branch = Some("fix/login".parse().expect("a branch"));

    let found = GitCheckouts.find(&machine.project, &[]).await;
    let mut worktrees = found.worktrees.into_iter();
    let found = worktrees.find(|it| it.path == path).expect("found");
    assert_eq!(found.branch, its_branch);
    let work = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await;
    assert_eq!(work.expect("read").branch, its_branch);
}

/// The origin of a [`Machine`] with a file whose checkout stops until the test lets it go on, so that git can be cut
/// off in the middle of making a worktree.
struct SlowCheckout {
    machine: Machine,
    started: PathBuf,
    go_on: PathBuf,
}

impl SlowCheckout {
    fn new() -> Self {
        let machine = Machine::new();
        let above = machine.project.parent().expect("a directory").to_owned();
        let (started, go_on) = (above.join("started"), above.join("go-on"));
        fs::write(machine.origin.join(".gitattributes"), "slow filter=slow\n").expect("written");
        fs::write(machine.origin.join(".gitignore"), "ignored\n").expect("written");
        fs::write(machine.origin.join("first"), "a file\n").expect("written");
        fs::write(machine.origin.join("slow"), "a slow file\n").expect("written");
        git(&machine.origin, &["add", "--all"]);
        commit(&machine.origin, "files");
        let main = machine.at("main");
        git(&main, &["fetch", "--quiet"]);
        let filter = format!(
            "cat; touch '{}'; while [ ! -e '{}' ]; do sleep 0.02; done",
            started.display(),
            go_on.display()
        );
        git(&main, &["config", "filter.slow.smudge", &filter]);
        Self {
            machine,
            started,
            go_on,
        }
    }

    /// The worktree `authz`, to be made again.
    fn again(&self) -> WorktreeToMake {
        WorktreeToMake {
            at_path: AtPath::HalfMade {
                within: self.machine.project.clone(),
            },
            ..self
                .machine
                .worktree("authz", "feat/authz", BranchStart::Existing)
        }
    }

    async fn has_started(&self) {
        while !self.started.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Kills git, with all that it started, while it makes the worktree `authz`.
    async fn cut_off(&self) -> PathBuf {
        let mut git = Command::new("git")
            .arg("-C")
            .arg(self.machine.at("main"))
            .args(["worktree", "add", "--quiet", "-b", "feat/authz"])
            .args(["../authz", "origin/main"])
            .process_group(0)
            .spawn()
            .expect("git runs");
        self.has_started().await;
        kill_process_group(Pid::from_child(&git), Signal::KILL).expect("killed");
        git.wait().expect("it ended");
        fs::write(&self.go_on, "").expect("written");
        self.machine.at("authz")
    }
}

#[tokio::test]
async fn a_worktree_that_git_was_cut_off_while_making_is_found_as_that_and_made_again() {
    let slow = SlowCheckout::new();
    let path = slow.cut_off().await;
    fs::write(path.join("first"), "a fi").expect("written");

    let found = GitCheckouts
        .find(&slow.machine.project, &[])
        .await
        .worktrees;
    let unexpected = WorktreeToMake {
        at_path: AtPath::Nothing,
        ..slow.again()
    };
    let refused = GitCheckouts.make(&unexpected).await;
    let made = GitCheckouts.make(&slow.again()).await;

    let kinds = found.iter().map(|it| (&it.path, it.kind));
    assert_eq!(
        kinds.collect::<Vec<_>>(),
        [
            (&path, WorktreeKind::HalfMade),
            (&slow.machine.at("main"), WorktreeKind::Clone),
        ]
    );
    assert_eq!(
        refused,
        Err(MakeWorktreeError::PathTaken { path: path.clone() })
    );
    assert!(made.is_ok(), "{made:?}");
    let first = fs::read_to_string(path.join("first")).expect("a file");
    assert_eq!(first, "a file\n");
    assert_eq!(git(&path, &["branch", "--show-current"]), "feat/authz");
    assert_eq!(
        GitCheckouts
            .work_in(&path, &slow.machine.project, &BTreeMap::new())
            .await
            .map(|at| at.work),
        Ok(WorkToLose::default())
    );
    let found = GitCheckouts
        .find(&slow.machine.project, &[])
        .await
        .worktrees;
    assert_eq!(found[0].kind, WorktreeKind::Linked);
}

#[tokio::test]
async fn a_half_made_worktree_with_a_file_or_a_branch_of_somebody_else_stays() {
    let slow = SlowCheckout::new();
    let path = slow.cut_off().await;
    let other = WorktreeToMake {
        branch: "feat/other".parse().expect("a branch"),
        ..slow.again()
    };

    assert_eq!(
        GitCheckouts.make(&other).await,
        Err(MakeWorktreeError::PathTaken { path: path.clone() })
    );
    for (file, text) in [("ignored", "mine"), ("first", "mine")] {
        let before = fs::read(path.join(file)).ok();
        fs::write(path.join(file), text).expect("written");
        let work = WorkToLose {
            uncommitted: 1,
            unpushed: 0,
            only_tagged: 0,
        };

        let made = GitCheckouts.make(&slow.again()).await;
        let removed = GitCheckouts
            .remove(
                &to_remove(&path, IfWorkIsLost::Refuse),
                &slow.machine.project,
            )
            .await;

        assert!(
            matches!(made, Err(MakeWorktreeError::NotMade { .. })),
            "{made:?}"
        );
        assert_eq!(
            removed,
            Err(RemoveWorktreeError::WorkWouldBeLost {
                path: path.clone(),
                work
            })
        );
        let kept = fs::read_to_string(path.join(file)).expect("a file");
        assert_eq!(kept, text);
        match before {
            Some(before) => fs::write(path.join(file), before).expect("written"),
            None => fs::remove_file(path.join(file)).expect("removed"),
        }
    }

    let removed = GitCheckouts
        .remove(
            &to_remove(&path, IfWorkIsLost::Refuse),
            &slow.machine.project,
        )
        .await;
    assert_eq!(removed, Ok(()));
    assert!(!path.exists());
}

#[tokio::test]
async fn a_worktree_that_git_still_makes_is_left_to_it() {
    let slow = SlowCheckout::new();
    let new = slow
        .machine
        .worktree("authz", "feat/authz", BranchStart::DefaultBranch);
    let path = new.path.clone();
    let making = tokio::spawn(async move { GitCheckouts.make(&new).await });
    slow.has_started().await;

    let again = GitCheckouts.make(&slow.again()).await;
    let removed = GitCheckouts
        .remove(
            &to_remove(&path, IfWorkIsLost::LoseIt),
            &slow.machine.project,
        )
        .await;
    fs::write(&slow.go_on, "").expect("written");
    let made = making.await.expect("it ends");

    assert!(
        matches!(again, Err(MakeWorktreeError::GitAtWork { .. })),
        "{again:?}"
    );
    assert!(
        matches!(removed, Err(RemoveWorktreeError::GitAtWork { .. })),
        "{removed:?}"
    );
    assert!(made.is_ok(), "{made:?}");
    assert!(path.join("slow").exists());
}

/// Names the worktree that [`removes_a_worktree_until_it_is_killed`] removes.
const TO_REMOVE: &str = "KOMRADE_TEST_REMOVES";

/// The process that the test below kills. It does nothing in a run of the tests.
#[tokio::test]
async fn removes_a_worktree_until_it_is_killed() {
    if let Some(path) = std::env::var_os(TO_REMOVE) {
        let path = Path::new(&path);
        let within = path.parent().expect("a directory");
        GitCheckouts
            .remove(&to_remove(path, IfWorkIsLost::Refuse), within)
            .await
            .expect("removed");
    }
}

#[tokio::test]
async fn a_removal_that_was_killed_leaves_a_worktree_for_as_long_as_it_leaves_a_file() {
    let machine = Machine::new();
    let files = machine.origin.join("files");
    fs::create_dir_all(&files).expect("a directory");
    for number in 0..5_000 {
        fs::write(files.join(number.to_string()), "text").expect("written");
    }
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    git(&machine.at("main"), &["fetch", "--quiet"]);
    let path = machine.make("authz", "feat/authz").await;
    let lock = machine.at("main/.git/worktrees/authz/locked");

    let mut removing = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", "removes_a_worktree_until_it_is_killed"])
        .env(TO_REMOVE, &path)
        .process_group(0)
        .spawn()
        .expect("it runs");
    while !lock.exists() && removing.try_wait().expect("a status").is_none() {
        std::thread::yield_now();
    }
    // With the git that it started, which would go on removing. All of it may have ended already.
    let _ = kill_process_group(Pid::from_child(&removing), Signal::KILL);
    removing.wait().expect("it ended");

    // Where the kill hits is up to the machine, and each moment leaves one of these.
    assert!(path.join(".git").exists() || !path.join("files").exists());
    assert_eq!(
        GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await
            .map(|at| at.work),
        Ok(WorkToLose::default())
    );
    let removed = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;
    assert_eq!(removed, Ok(()));
    assert!(!path.exists());
    let main = machine.at("main");
    assert_eq!(git(&main, &["worktree", "list"]).lines().count(), 1);
}

/// Has the removal of the worktree at `path` stop at its directory `held`, which cannot be emptied meanwhile.
async fn stop_removing(machine: &Machine, path: &Path) {
    stop_removing_this(machine, &to_remove(path, IfWorkIsLost::Refuse)).await;
}

/// The same, with what was agreed to for `worktree`.
async fn stop_removing_this(machine: &Machine, worktree: &WorktreeToRemove) {
    let held = worktree.path.join("held");
    fs::set_permissions(&held, Permissions::from_mode(0o555)).expect("read-only");
    let stopped = GitCheckouts.remove(worktree, &machine.project).await;
    fs::set_permissions(&held, Permissions::from_mode(0o755)).expect("writable");
    assert!(
        matches!(stopped, Err(RemoveWorktreeError::HalfRemoved { .. })),
        "{stopped:?}"
    );
}

#[tokio::test]
async fn a_removal_that_stopped_and_was_finished_by_hand_frees_the_branch() {
    let machine = Machine::new();
    fs::create_dir_all(machine.origin.join("held")).expect("a directory");
    fs::write(machine.origin.join("held/file"), "text").expect("written");
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    let main = machine.at("main");
    git(&main, &["fetch", "--quiet"]);

    for (name, left) in [
        ("gone", None),
        ("empty", Some(None)),
        ("mine", Some(Some("mine"))),
    ] {
        let path = machine.make(name, &format!("feat/{name}")).await;
        stop_removing(&machine, &path).await;
        fs::remove_dir_all(&path).expect("removed");
        if let Some(file) = left {
            fs::create_dir_all(&path).expect("a directory");
            if let Some(file) = file {
                fs::write(path.join(file), "text").expect("written");
            }
        }

        let removed = GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
            .await;

        if left == Some(Some("mine")) {
            assert!(
                matches!(removed, Err(RemoveWorktreeError::WithoutGit { .. })),
                "{removed:?}"
            );
            assert!(path.join("mine").exists());
        } else {
            assert_eq!(removed, Ok(()), "{name}");
            assert!(!path.exists());
            git(&main, &["switch", "--quiet", &format!("feat/{name}")]);
        }
    }
}

#[tokio::test]
async fn a_removal_that_was_cut_off_is_not_done_while_its_disk_or_its_clone_is_missing() {
    let machine = Machine::new();
    fs::create_dir_all(machine.origin.join("held")).expect("a directory");
    fs::write(machine.origin.join("held/file"), "text").expect("written");
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    let main = machine.at("main");
    git(&main, &["fetch", "--quiet"]);
    let path = machine.make("authz", "feat/authz").await;
    stop_removing(&machine, &path).await;
    let away = machine.project.with_file_name("away");
    let look_and_remove = async || {
        let work = GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await;
        let removed = GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::LoseIt), &machine.project)
            .await;
        (work, removed)
    };

    fs::rename(&machine.project, &away).expect("moved");
    let without_directory = look_and_remove().await;
    fs::create_dir(&machine.project).expect("a directory");
    let in_an_empty_one = look_and_remove().await;
    fs::remove_dir(&machine.project).expect("removed");
    fs::rename(&away, &machine.project).expect("moved back");
    assert!(path.join(".git").exists());

    fs::remove_dir_all(&path).expect("removed by hand");
    let head = main.join(".git/HEAD");
    let was = fs::read(&head).expect("a HEAD");
    fs::remove_file(&head).expect("removed");
    let with_broken_clone = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;
    fs::write(&head, was).expect("written");
    let removed = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;

    assert!(
        matches!(
            without_directory,
            (
                Err(ReadWorktreeError::Stays { .. }),
                Err(RemoveWorktreeError::NotRemoved { .. })
            )
        ),
        "no consent ends it: {without_directory:?}"
    );
    assert!(
        matches!(
            in_an_empty_one,
            (
                Err(ReadWorktreeError::NothingFound { .. }),
                Err(RemoveWorktreeError::NothingFound { .. })
            )
        ),
        "as where a disk was mounted: {in_an_empty_one:?}"
    );
    assert!(
        matches!(
            with_broken_clone,
            Err(RemoveWorktreeError::NothingFound { .. })
        ),
        "{with_broken_clone:?}"
    );
    assert_eq!(removed, Ok(()));
    git(&main, &["switch", "--quiet", "feat/authz"]);
}

#[tokio::test]
async fn a_search_lists_what_it_cannot_read_and_the_projects_that_are_not_there() {
    let machine = Machine::new();
    let (broken, missing) = (machine.at("broken"), machine.at("docs"));
    fs::create_dir(&broken).expect("a directory");
    fs::write(broken.join(".git"), "gitdir: ../nowhere\n").expect("written");

    let found = GitCheckouts
        .find(&machine.project, std::slice::from_ref(&missing))
        .await;
    let gone = GitCheckouts.find(&missing, &[]).await;
    fs::create_dir(&missing).expect("a directory");
    let empty = GitCheckouts
        .find(&machine.project, std::slice::from_ref(&missing))
        .await;

    assert_eq!(found.worktrees.len(), 1, "{found:?}");
    assert!(found.broken.keys().eq([&broken]), "{found:?}");
    assert!(found.unreadable.keys().eq([&missing]), "{found:?}");
    assert!(gone.unreadable.keys().eq([&missing]), "{gone:?}");
    assert!(empty.unreadable.is_empty(), "{empty:?}");
    assert!(empty.empty.iter().eq([&missing]), "{empty:?}");
}

#[tokio::test]
async fn a_change_in_a_submodule_is_work_also_when_its_removal_stopped_half_way() {
    let machine = Machine::new();
    let lib = machine.project.with_file_name("lib");
    fs::create_dir_all(&lib).expect("a directory");
    git(&lib, &["init", "--quiet", "--initial-branch", "main"]);
    fs::write(lib.join("file"), "text").expect("written");
    git(&lib, &["add", "--all"]);
    commit(&lib, "a library");
    fs::create_dir_all(machine.origin.join("held")).expect("a directory");
    fs::write(machine.origin.join("held/file"), "text").expect("written");
    let url = lib.to_str().expect("a path");
    let from_disk = ["-c", "protocol.file.allow=always", "submodule", "--quiet"];
    git(
        &machine.origin,
        &[&from_disk[..], &["add", url, "lib"]].concat(),
    );
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    let main = machine.at("main");
    git(&main, &["fetch", "--quiet"]);
    let path = machine.make("authz", "feat/authz").await;
    git(&path, &[&from_disk[..], &["update", "--init"]].concat());
    git(&main, &["config", "submodule.lib.ignore", "all"]);
    let lib = path.join("lib");
    let one = WorkToLose {
        uncommitted: 1,
        unpushed: 0,
        only_tagged: 0,
    };
    let would_be_lost = || {
        Err(RemoveWorktreeError::WorkWouldBeLost {
            path: path.clone(),
            work: one,
        })
    };

    fs::write(lib.join("file"), "changed").expect("written");
    let changed = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;
    fs::write(lib.join("file"), "text").expect("written");
    stop_removing(&machine, &path).await;
    let left = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await
        .map(|at| at.work);
    if lib.exists() {
        fs::remove_dir_all(&lib).expect("removed");
    }
    fs::create_dir_all(&lib).expect("a directory");
    fs::write(lib.join("mine"), "text").expect("written");
    let refused = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;
    let is_kept = lib.join("mine").exists();
    fs::remove_file(lib.join("mine")).expect("removed");
    let removed = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;

    assert_eq!(changed, would_be_lost());
    assert_eq!(left, Ok(WorkToLose::default()));
    assert_eq!(refused, would_be_lost());
    assert!(is_kept);
    assert_eq!(removed, Ok(()));
    assert!(!path.exists());
}

#[tokio::test]
async fn a_commit_in_a_submodule_since_its_removal_stopped_is_work_when_no_remote_has_it() {
    let machine = Machine::new();
    let lib = machine.project.with_file_name("lib");
    fs::create_dir_all(&lib).expect("a directory");
    git(&lib, &["init", "--quiet", "--initial-branch", "main"]);
    commit(&lib, "a library");
    fs::create_dir_all(machine.origin.join("held")).expect("a directory");
    fs::write(machine.origin.join("held/file"), "text").expect("written");
    let url = lib.to_str().expect("a path");
    let from_disk = ["-c", "protocol.file.allow=always", "submodule", "--quiet"];
    git(
        &machine.origin,
        &[&from_disk[..], &["add", url, "lib"]].concat(),
    );
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    git(&machine.at("main"), &["fetch", "--quiet"]);
    let path = machine.make("authz", "feat/authz").await;
    git(&path, &[&from_disk[..], &["update", "--init"]].concat());

    stop_removing(&machine, &path).await;
    git(&path, &["reset", "--quiet", "--hard"]);
    git(&path, &[&from_disk[..], &["update", "--init"]].concat());
    commit(&path.join("lib"), "on no remote");
    git(&path, &["add", "lib"]);
    commit(&path, "its pointer");
    let without_check = ["push", "--quiet", "--recurse-submodules=no", "origin"];
    git(&path, &[&without_check[..], &["feat/authz"]].concat());
    let refused = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;

    assert_eq!(
        refused,
        Err(RemoveWorktreeError::WorkWouldBeLost {
            path: path.clone(),
            work: WorkToLose {
                uncommitted: 0,
                unpushed: 1,
                only_tagged: 0,
            },
        })
    );
    assert!(path.join("lib/.git").exists());
}

#[tokio::test]
async fn a_worktree_on_a_branch_without_commits_is_only_removed_when_told_to_lose_it() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    git(&path, &["switch", "--quiet", "--orphan", "feat/new"]);
    fs::write(path.join("mine"), "text").expect("written");
    git(&path, &["add", "mine"]);

    let refused = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;
    let is_kept = path.join("mine").exists();
    let forced = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::LoseIt), &machine.project)
        .await;

    assert!(
        matches!(refused, Err(RemoveWorktreeError::WorkWouldBeLost { .. })),
        "{refused:?}"
    );
    assert!(is_kept);
    assert_eq!(forced, Ok(()));
    assert!(!path.exists());
}

/// A repository at `path` with one commit that is nowhere else.
fn repository_at(path: &Path) {
    fs::create_dir_all(path).expect("a directory");
    git(path, &["init", "--quiet", "--initial-branch", "main"]);
    commit(path, "nowhere else");
}

/// A machine whose worktrees ignore everything in `ignored`.
fn machine_that_ignores() -> Machine {
    let machine = Machine::new();
    fs::write(machine.origin.join(".gitignore"), "/ignored/\n.env\n").expect("written");
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    git(&machine.at("main"), &["fetch", "--quiet"]);
    machine
}

fn work(uncommitted: usize, unpushed: usize) -> WorkToLose {
    WorkToLose {
        uncommitted,
        unpushed,
        only_tagged: 0,
    }
}

fn named(paths: &[&Path]) -> BTreeSet<PathBuf> {
    paths.iter().map(|path| path.to_path_buf()).collect()
}

#[tokio::test]
async fn a_repository_in_an_ignored_directory_is_only_removed_when_it_is_named() {
    let machine = machine_that_ignores();
    fs::create_dir_all(machine.origin.join("held")).expect("a directory");
    fs::write(machine.origin.join("held/file"), "text").expect("written");
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "more files");
    git(&machine.at("main"), &["fetch", "--quiet"]);

    for (name, args) in [
        ("worktree", &["worktree", "add", "--quiet", "--detach"][..]),
        ("clone", &["init", "--quiet"]),
        ("bare", &["init", "--quiet", "--bare"]),
    ] {
        let path = machine.make(name, &format!("feat/{name}")).await;
        fs::write(path.join(".env"), "text").expect("written");
        fs::create_dir_all(path.join("ignored/build")).expect("a directory");
        fs::write(path.join("ignored/build/file"), "text").expect("written");
        let before = GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await
            .map(|at| at.nested);
        let nested = path.join("ignored/worktrees/one");
        let target = nested.to_str().expect("a path");
        git(&path, &[args, &[target]].concat());
        let holds = || {
            Err(RemoveWorktreeError::HoldsRepository {
                path: path.clone(),
                repository: nested.clone(),
            })
        };

        let at = GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await
            .expect("read");
        let refused = GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::LoseIt), &machine.project)
            .await;
        let locked = machine.at(&format!("main/.git/worktrees/{name}/locked"));

        assert_eq!(before, Ok(Vec::new()), "{name}");
        let clean = Nested {
            path: nested.clone(),
            work: Ok(WorkToLose::default()),
        };
        assert_eq!((at.work, at.nested), (WorkToLose::default(), vec![clean]));
        assert_eq!(refused, holds());
        assert!(nested.exists() && !locked.exists());

        fs::rename(&nested, machine.at("aside")).expect("moved");
        stop_removing(&machine, &path).await;
        fs::create_dir_all(nested.parent().expect("a directory")).expect("a directory");
        fs::rename(machine.at("aside"), &nested).expect("moved");
        let resumed = GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::LoseIt), &machine.project)
            .await;
        let is_kept = nested.exists();
        let removed = GitCheckouts
            .remove(
                &WorktreeToRemove {
                    named: named(&[&nested]),
                    ..to_remove(&path, IfWorkIsLost::Refuse)
                },
                &machine.project,
            )
            .await;

        assert_eq!(resumed, holds());
        assert!(is_kept);
        assert_eq!(removed, Ok(()));
        assert!(!path.exists());
    }
}

#[tokio::test]
async fn every_nested_repository_is_told_with_its_own_work_and_each_has_to_be_named() {
    let machine = machine_that_ignores();
    let path = machine.make("authz", "feat/authz").await;
    let [seen, first, second, deeper, linked, broken] = [
        "seen",
        "ignored/first",
        "ignored/second",
        "ignored/second/vendor/deeper",
        "ignored/.worktrees/linked",
        "ignored/zz-broken",
    ]
    .map(|below| path.join(below));
    for repository in [&seen, &first, &second, &deeper] {
        repository_at(repository);
    }
    // A branch that is not checked out, and a stash.
    git(&seen, &["switch", "--quiet", "-c", "other"]);
    commit(&seen, "on another branch");
    git(&seen, &["switch", "--quiet", "main"]);
    fs::write(first.join("file"), "text").expect("written");
    git(&first, &["add", "file"]);
    git(&first, &["stash", "--quiet"]);
    let target = linked.to_str().expect("a path");
    let of_the_same_clone = ["worktree", "add", "--quiet", "-b", "feat/linked", target];
    git(&path, &of_the_same_clone);
    fs::write(linked.join("mine"), "text").expect("written");
    // Git would read the worktree around it.
    fs::create_dir_all(broken.join(".git")).expect("a directory");

    let at = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await
        .expect("read");
    let all = [&seen, &first, &second, &deeper, &linked, &broken].map(PathBuf::as_path);
    let mut refused = Vec::new();
    for left_out in all {
        let mut others = named(&all);
        others.remove(left_out);
        let removed = GitCheckouts
            .remove(
                &WorktreeToRemove {
                    named: others,
                    ..to_remove(&path, IfWorkIsLost::LoseIt)
                },
                &machine.project,
            )
            .await;
        refused.push((left_out, removed));
    }
    let are_kept = all.iter().all(|nested| nested.join(".git").exists());
    let forced = GitCheckouts
        .remove(
            &WorktreeToRemove {
                named: named(&all),
                ..to_remove(&path, IfWorkIsLost::LoseIt)
            },
            &machine.project,
        )
        .await;

    assert_eq!(at.work.uncommitted, 1, "git names a repository as one file");
    let told: Vec<_> = at
        .nested
        .iter()
        .map(|nested| (nested.path.as_path(), nested.work.clone().ok()))
        .collect();
    let mut expected = vec![
        (all[0], Some(work(0, 2))),
        // Its commit, and the two of its stash.
        (all[1], Some(work(0, 3))),
        // Git names what is nested in it as one file.
        (all[2], Some(work(1, 1))),
        (all[3], Some(work(0, 1))),
        (all[4], Some(work(1, 0))),
        (all[5], None),
    ];
    expected.sort_by_key(|(path, _)| *path);
    assert_eq!(told, expected);
    for (left_out, removed) in refused {
        let held = Err(RemoveWorktreeError::HoldsRepository {
            path: path.clone(),
            repository: left_out.into(),
        });
        assert_eq!(removed, held);
    }
    assert!(are_kept);
    assert_eq!(forced, Ok(()));
    assert!(!path.exists());
}

fn to_remove(path: &Path, if_work_is_lost: IfWorkIsLost) -> WorktreeToRemove {
    WorktreeToRemove {
        path: path.into(),
        if_work_is_lost,
        named: BTreeSet::new(),
        merged_at: None,
    }
}

#[tokio::test]
async fn commits_are_no_work_while_the_commit_that_was_merged_is_checked_out() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    commit(&path, "first");
    commit(&path, "second");
    let at = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await
        .expect("read");
    let merged = head(&path);
    let remove = async || {
        let worktree = WorktreeToRemove {
            merged_at: Some(merged.clone()),
            ..to_remove(&path, IfWorkIsLost::Refuse)
        };
        GitCheckouts.remove(&worktree, &machine.project).await
    };
    let lost = |work| {
        Err(RemoveWorktreeError::WorkWouldBeLost {
            path: path.clone(),
            work,
        })
    };

    fs::write(path.join("new"), "text").expect("written");
    let with_a_file = remove().await;
    fs::remove_file(path.join("new")).expect("removed");
    commit(&path, "since it was looked at");
    let one_later = remove().await;
    git(&path, &["reset", "--quiet", "--hard", "HEAD~2"]);
    let one_before = remove().await;
    git(&path, &["reset", "--quiet", "--hard", &merged]);
    let at_the_commit = remove().await;

    assert_eq!(at.work, work(0, 2));
    let expected = HeadAt {
        commit: merged.clone(),
        unpushed: 2,
    };
    assert_eq!(at.head, Some(expected));
    assert_eq!(with_a_file, lost(work(1, 0)));
    assert_eq!(one_later, lost(work(0, 3)));
    assert_eq!(one_before, lost(work(0, 1)));
    assert_eq!(at_the_commit, Ok(()));
    assert!(!path.exists());
    let main = machine.at("main");
    assert_eq!(git(&main, &["rev-parse", "feat/authz"]), merged);
}

/// Begins to rebase the last commit at `path`, with `args`, and stops before that commit is taken over.
fn stop_a_rebase(path: &Path, args: &[&str]) {
    let first = r#"f() { { echo break; cat "$1"; } > "$1.new" && mv "$1.new" "$1"; }; f"#;
    let editor = format!("sequence.editor={first}");
    let rebase = ["-c", &editor, "rebase", "--quiet", "--interactive"];
    git(path, &[&rebase[..], args, &["HEAD~1"]].concat());
    let seen = git(path, &["status", "--porcelain"]);
    assert_eq!(seen, "", "git status says nothing of it");
}

#[tokio::test]
async fn what_a_rebase_put_aside_is_work_until_it_ends() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    let write = |text: &str| {
        fs::write(path.join("one"), text).expect("written");
        fs::write(path.join("two"), text).expect("written");
    };
    write("committed");
    git(&path, &["add", "--all"]);
    commit(&path, "on no remote");
    write("not committed");

    stop_a_rebase(&path, &["--autostash"]);
    let removed = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;

    let lost = RemoveWorktreeError::WorkWouldBeLost {
        path: path.clone(),
        work: work(2, 1),
    };
    assert_eq!(removed, Err(lost));
    git(&path, &["rebase", "--continue"]);
    let text = fs::read_to_string(path.join("one")).expect("it is still there");
    assert_eq!(text, "not committed");
}

#[tokio::test]
async fn a_rebase_that_stopped_on_a_merged_commit_is_work_with_the_commits_of_its_branch() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    commit(&path, "on no remote");
    stop_a_rebase(&path, &[]);
    let merged = head(&path);
    let work_now = async || {
        let at = GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await;
        at.expect("read")
    };

    let at = work_now().await;
    let worktree = WorktreeToRemove {
        merged_at: Some(merged.clone()),
        ..to_remove(&path, IfWorkIsLost::Refuse)
    };
    let removed = GitCheckouts.remove(&worktree, &machine.project).await;

    assert_eq!(at.work, work(1, 1));
    let on_a_remote = HeadAt {
        commit: merged,
        unpushed: 0,
    };
    assert_eq!(at.head, Some(on_a_remote));
    let lost = RemoveWorktreeError::WorkWouldBeLost {
        path: path.clone(),
        work: work(1, 1),
    };
    assert_eq!(removed, Err(lost));
    git(&path, &["rebase", "--abort"]);
    assert_eq!(work_now().await.work, work(0, 1));
}

/// Takes `commit` out of the repository of the worktree at `path`, as git does with one that nothing named for long.
fn prune(path: &Path, commit: &str) {
    let object = format!("objects/{}/{}", &commit[..2], &commit[2..]);
    let kept = git(path, &["rev-parse", "--git-path", &object]);
    fs::remove_file(path.join(kept)).expect("it was there");
}

#[tokio::test]
async fn what_a_rebase_names_and_git_does_not_have_any_more_counts_as_one_change() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    fs::write(path.join("one"), "committed").expect("written");
    git(&path, &["add", "--all"]);
    commit(&path, "on no remote");
    let branch = head(&path);
    fs::write(path.join("one"), "not committed").expect("written");
    stop_a_rebase(&path, &["--autostash"]);
    let removed = async || {
        GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
            .await
    };
    let lost = Err(RemoveWorktreeError::WorkWouldBeLost {
        path: path.clone(),
        work: work(1, 1),
    });
    assert_eq!(removed().await, lost);

    let kept = git(
        &path,
        &["rev-parse", "--git-path", "rebase-merge/autostash"],
    );
    let aside = fs::read_to_string(path.join(kept)).expect("read");
    prune(&path, aside.trim());
    assert_eq!(removed().await, lost, "without what was put aside");

    git(&path, &["update-ref", "-d", "refs/heads/feat/authz"]);
    prune(&path, &branch);
    assert_eq!(removed().await, lost, "without the commits of the branch");
}

#[tokio::test]
async fn a_rebase_in_a_whole_clone_is_work_too() {
    let machine = Machine::new();
    let clone = machine.at("main");
    commit(&clone, "on no remote");

    stop_a_rebase(&clone, &[]);
    let at = GitCheckouts
        .work_in_clone(&clone, &machine.project, &BTreeMap::new())
        .await;

    assert_eq!(at.expect("read").work, work(1, 1));
}

#[tokio::test]
async fn a_removal_of_a_merged_branch_that_stopped_half_way_goes_on_at_the_same_commit() {
    let machine = Machine::new();
    fs::create_dir_all(machine.origin.join("held")).expect("a directory");
    fs::write(machine.origin.join("held/file"), "text").expect("written");
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    git(&machine.at("main"), &["fetch", "--quiet"]);
    let path = machine.make("authz", "feat/authz").await;
    commit(&path, "on no remote");
    let merged = WorktreeToRemove {
        merged_at: Some(head(&path)),
        ..to_remove(&path, IfWorkIsLost::Refuse)
    };

    stop_removing_this(&machine, &merged).await;
    let at = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await
        .expect("read");
    let not_known = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;
    let removed = GitCheckouts.remove(&merged, &machine.project).await;

    assert_eq!(at.work, work(0, 1));
    assert_eq!(at.head.map(|head| head.commit), merged.merged_at);
    assert_eq!(
        not_known,
        Err(RemoveWorktreeError::WorkWouldBeLost {
            path: path.clone(),
            work: work(0, 1),
        })
    );
    assert_eq!(removed, Ok(()));
    assert!(!path.exists());
}

/// Leaves a commit in the repository at `path` that only the new tag `name` holds.
fn commit_only_tagged(path: &Path, name: &str) {
    git(path, &["switch", "--quiet", "--detach"]);
    commit(path, name);
    git(path, &["tag", name]);
    git(path, &["switch", "--quiet", "--detach", "HEAD~1"]);
}

#[tokio::test]
async fn commits_that_only_a_tag_holds_are_told_of_a_nested_repository() {
    let machine = machine_that_ignores();
    let path = machine.make("authz", "feat/authz").await;
    let [alone, cloned] = ["ignored/alone", "ignored/cloned"].map(|below| path.join(below));
    repository_at(&alone);
    let target = cloned.to_str().expect("a path");
    let origin = machine.origin.to_str().expect("a path");
    git(&path, &["clone", "--quiet", origin, target]);
    let before = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await
        .expect("read");
    for repository in [&alone, &cloned] {
        commit_only_tagged(repository, "v1");
    }

    let after = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await
        .expect("read");

    let told = |at: WorkAt| at.nested.into_iter().map(|it| it.work).collect::<Vec<_>>();
    assert_eq!(told(before), [Ok(work(0, 1)), Ok(work(0, 0))]);
    let only_tagged = WorkToLose {
        only_tagged: 1,
        ..WorkToLose::default()
    };
    // The one without a remote has its tag from nowhere else.
    assert_eq!(told(after), [Ok(work(0, 2)), Ok(only_tagged)]);
}

#[tokio::test]
async fn a_stash_and_a_commit_that_only_a_tag_holds_in_a_submodule_are_work_of_its_worktree() {
    let machine = Machine::new();
    let lib = machine.project.with_file_name("lib");
    repository_at(&lib);
    fs::write(lib.join("file"), "text").expect("written");
    git(&lib, &["add", "--all"]);
    commit(&lib, "a file");
    let url = lib.to_str().expect("a path");
    let from_disk = ["-c", "protocol.file.allow=always", "submodule", "--quiet"];
    git(
        &machine.origin,
        &[&from_disk[..], &["add", url, "lib"]].concat(),
    );
    commit(&machine.origin, "a submodule");
    git(&machine.at("main"), &["fetch", "--quiet"]);

    for (name, expected) in [
        ("untouched", WorkToLose::default()),
        // A stash is two commits.
        ("stashed", work(0, 2)),
        (
            "tagged",
            WorkToLose {
                only_tagged: 1,
                ..WorkToLose::default()
            },
        ),
    ] {
        let path = machine.make(name, &format!("feat/{name}")).await;
        git(&path, &[&from_disk[..], &["update", "--init"]].concat());
        let lib = path.join("lib");
        match name {
            "stashed" => {
                fs::write(lib.join("file"), "changed").expect("written");
                git(&lib, &["stash", "--quiet"]);
            }
            "tagged" => commit_only_tagged(&lib, "v1"),
            _ => {}
        }

        let at = GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await
            .expect("read");
        let removed = GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
            .await;

        assert_eq!((at.work, at.nested), (expected, Vec::new()), "{name}");
        let lost = Err(RemoveWorktreeError::WorkWouldBeLost {
            path: path.clone(),
            work: expected,
        });
        let is_kept = !expected.is_none();
        assert_eq!(removed, if is_kept { lost } else { Ok(()) }, "{name}");
        assert_eq!(lib.join(".git").exists(), is_kept, "{name}");
    }
}

#[tokio::test]
async fn a_repository_that_was_added_without_a_submodule_is_told_and_its_worktree_is_read() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    let inner = path.join("inner");
    repository_at(&inner);
    git(&path, &["add", "inner"]);

    let at = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await
        .expect("read");
    let refused = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::LoseIt), &machine.project)
        .await;
    let is_kept = inner.join(".git").exists();
    let forced = GitCheckouts
        .remove(
            &WorktreeToRemove {
                named: named(&[&inner]),
                ..to_remove(&path, IfWorkIsLost::LoseIt)
            },
            &machine.project,
        )
        .await;

    assert_eq!(at.work, work(1, 1));
    assert_eq!(
        at.nested,
        [Nested {
            path: inner.clone(),
            work: Ok(work(0, 1)),
        }]
    );
    assert_eq!(
        refused,
        Err(RemoveWorktreeError::HoldsRepository {
            path: path.clone(),
            repository: inner,
        })
    );
    assert!(is_kept);
    assert_eq!(forced, Ok(()));
    assert!(!path.exists());
}

#[tokio::test]
async fn a_nested_repository_is_told_and_kept_also_when_the_clone_of_its_worktree_is_gone() {
    let machine = machine_that_ignores();
    let path = machine.make("authz", "feat/authz").await;
    let nested = path.join("ignored/one");
    repository_at(&nested);
    fs::rename(machine.at("main"), machine.at("moved")).expect("moved");

    let read = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await;
    let refused = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::LoseIt), &machine.project)
        .await;

    let Err(ReadWorktreeError::NotRead { nested: told, .. }) = read else {
        panic!("it was read: {read:?}");
    };
    assert_eq!(
        told,
        [Nested {
            path: nested.clone(),
            work: Ok(work(0, 1)),
        }]
    );
    assert!(
        matches!(refused, Err(RemoveWorktreeError::HoldsRepository { .. })),
        "{refused:?}"
    );
    assert!(nested.join(".git").exists());
}

#[tokio::test]
async fn a_change_that_comes_while_the_work_is_looked_at_is_seen_before_anything_goes() {
    let machine = Machine::new();
    fs::write(machine.origin.join(".gitattributes"), "last filter=late\n").expect("written");
    fs::write(machine.origin.join("first"), "text").expect("written");
    fs::write(machine.origin.join("last"), "text").expect("written");
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    let main = machine.at("main");
    git(&main, &["fetch", "--quiet"]);
    let path = machine.make("authz", "feat/authz").await;
    // Git runs it when it compares `last`, once it is done with `first`.
    let filter = "echo mine >> first; cat";
    git(&main, &["config", "filter.late.clean", filter]);
    fs::write(path.join("last"), "text").expect("written");

    let removed = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;

    assert!(
        matches!(removed, Err(RemoveWorktreeError::WorkWouldBeLost { .. })),
        "{removed:?}"
    );
    assert!(path.join("first").exists() && path.join("last").exists());
    assert!(!machine.at("main/.git/worktrees/authz/locked").exists());
}

#[tokio::test]
async fn a_removal_that_stopped_half_way_goes_on_and_keeps_a_file_that_came_since() {
    let machine = Machine::new();
    fs::write(machine.origin.join(".gitignore"), "target\n").expect("written");
    fs::write(machine.origin.join("first"), "text").expect("written");
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    git(&machine.at("main"), &["fetch", "--quiet"]);
    let path = machine.make("authz", "feat/authz").await;
    let target = path.join("target");
    fs::create_dir_all(&target).expect("a directory");
    fs::write(target.join("built"), "text").expect("written");
    fs::set_permissions(&target, Permissions::from_mode(0o555)).expect("read-only");

    let stopped = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;
    fs::set_permissions(&target, Permissions::from_mode(0o755)).expect("writable");
    for file in [".gitignore", "first"] {
        // Which of them went before it stopped is up to the file system.
        let _ = fs::remove_file(path.join(file));
    }
    let ignored = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await
        .map(|at| at.work);
    fs::write(path.join("mine"), "text").expect("written");
    let refused = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;
    let is_kept = path.join("mine").exists();
    let forced = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::LoseIt), &machine.project)
        .await;

    assert!(
        matches!(stopped, Err(RemoveWorktreeError::HalfRemoved { .. })),
        "{stopped:?}"
    );
    assert_eq!(ignored, Ok(WorkToLose::default()));
    assert_eq!(
        refused,
        Err(RemoveWorktreeError::WorkWouldBeLost {
            path: path.clone(),
            work: WorkToLose {
                uncommitted: 1,
                unpushed: 0,
                only_tagged: 0,
            },
        })
    );
    assert!(is_kept);
    assert_eq!(forced, Ok(()));
    assert!(!path.exists());
}

#[tokio::test]
async fn a_worktree_is_never_removed_through_a_symbolic_link() {
    let machine = Machine::new();
    let path = machine.make("0.19/authz", "feat/authz").await;
    let moved = machine.at("moved");
    git(
        &machine.at("main"),
        &["worktree", "move", "../0.19/authz", "../moved"],
    );
    fs::write(moved.join("mine"), "text").expect("written");
    symlink(&moved, &path).expect("a link");
    let folder = machine.at("0.20");
    symlink(&machine.project, &folder).expect("a link");

    for path in [path, folder.join("moved")] {
        let work = GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await;
        let removed = GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::LoseIt), &machine.project)
            .await;

        assert!(work.is_err(), "{work:?}");
        assert!(
            matches!(removed, Err(RemoveWorktreeError::NotRemoved { .. })),
            "{removed:?}"
        );
        assert!(moved.join("mine").exists());
    }
}

#[tokio::test]
async fn a_worktree_that_was_deleted_by_hand_can_be_made_again_unless_it_was_locked() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    let again = machine.worktree("authz", "feat/authz", BranchStart::Existing);
    let main = machine.at("main");
    commit(&path, "mine");
    let mine = head(&path);
    git(&main, &["worktree", "lock", "../authz"]);
    fs::remove_dir_all(&path).expect("removed");

    let locked = GitCheckouts.make(&again).await;
    git(&main, &["worktree", "unlock", "../authz"]);
    let made = GitCheckouts.make(&again).await;

    assert!(
        matches!(locked, Err(MakeWorktreeError::NotMade { .. })),
        "{locked:?}"
    );
    assert!(made.is_ok(), "{made:?}");
    assert_eq!(head(&path), mine);
}

#[tokio::test]
async fn a_worktree_that_was_moved_by_hand_with_staged_changes_stays_known() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    let moved = machine.at("moved");
    fs::write(path.join("mine"), "text").expect("written");
    git(&path, &["add", "mine"]);
    fs::rename(&path, &moved).expect("moved");
    let again = machine.worktree("authz", "feat/authz", BranchStart::Existing);

    let made = GitCheckouts.make(&again).await;

    assert!(
        matches!(made, Err(MakeWorktreeError::NotMade { .. })),
        "{made:?}"
    );
    assert_eq!(git(&moved, &["diff", "--cached", "--name-only"]), "mine");

    git(&moved, &["reset", "--quiet"]);
    let made_again = GitCheckouts.make(&again).await;
    assert!(made_again.is_ok(), "{made_again:?}");
    assert!(moved.join("mine").exists());
}

#[tokio::test]
async fn a_change_that_is_only_staged_in_a_half_made_worktree_is_somebodys() {
    let slow = SlowCheckout::new();
    let path = slow.cut_off().await;
    // Git left it, and stages nothing for as long as it is there.
    let lock = slow.machine.at("main/.git/worktrees/authz/index.lock");
    fs::remove_file(lock).expect("removed");
    git(&path, &["read-tree", "HEAD"]);
    fs::write(path.join("mine"), "text").expect("written");
    git(&path, &["add", "mine"]);
    fs::remove_file(path.join("mine")).expect("removed");

    let made = GitCheckouts.make(&slow.again()).await;

    assert!(
        matches!(made, Err(MakeWorktreeError::NotMade { .. })),
        "{made:?}"
    );
    assert_eq!(git(&path, &["show", ":mine"]), "text");
}

#[tokio::test]
async fn a_worktree_that_the_user_locked_is_whole_and_stays() {
    let machine = Machine::new();
    let locked = machine.make("locked", "feat/locked").await;
    git(&machine.at("main"), &["worktree", "lock", "../locked"]);

    let found = GitCheckouts.find(&machine.project, &[]).await.worktrees;
    let work = GitCheckouts
        .work_in(&locked, &machine.project, &BTreeMap::new())
        .await;
    let forced = GitCheckouts
        .remove(&to_remove(&locked, IfWorkIsLost::LoseIt), &machine.project)
        .await;

    assert_eq!(found[0].kind, WorktreeKind::Linked);
    assert!(
        matches!(work, Err(ReadWorktreeError::Stays { .. })),
        "{work:?}"
    );
    assert!(forced.is_err() && locked.exists(), "{forced:?}");
}

#[tokio::test]
async fn a_new_branch_starts_at_the_default_branch_of_origin_and_follows_none() {
    let machine = Machine::new();
    commit(&machine.origin, "second");
    git(&machine.at("main"), &["fetch", "--quiet"]);

    let made = machine.make("0.19/authz", "feat/authz").await;

    assert_eq!(head(&made), head(&machine.origin));
    assert_ne!(head(&made), head(&machine.at("main")));
    assert_eq!(
        git(
            &made,
            &["for-each-ref", "--format=%(upstream)", "refs/heads/feat"]
        ),
        ""
    );
}

#[tokio::test]
async fn a_branch_stacked_on_another_starts_where_the_clone_has_that_one() {
    let machine = Machine::new();
    let below = machine.make("authz", "feat/authz").await;
    commit(&below, "not pushed");
    let base = "feat/authz".parse().expect("a branch");
    let above = machine.worktree("authz-ui", "feat/authz-ui", BranchStart::Branch { base });

    GitCheckouts.make(&above).await.expect("made");

    assert_eq!(head(&above.path), head(&below));
}

#[tokio::test]
async fn a_named_base_is_the_one_of_origin_unless_the_one_of_the_clone_has_commits_of_its_own() {
    let machine = Machine::new();
    let clone = machine.at("main");
    let at_first = head(&clone);
    commit(&machine.origin, "second");
    let second = head(&machine.origin);
    for name in ["even", "old", "apart", "theirs"] {
        git(&machine.origin, &["branch", name]);
    }
    git(&clone, &["fetch", "--quiet"]);
    git(&clone, &["branch", "--no-track", "even", &second]);
    git(&clone, &["branch", "--no-track", "old", &at_first]);
    git(&clone, &["branch", "--no-track", "even-longer", &second]);
    commit(&clone, "mine");
    let mine = head(&clone);
    git(&clone, &["branch", "--no-track", "apart", &mine]);
    let both = |ahead, behind| Standing::Both { ahead, behind };
    let expected = [
        ("even", both(0, 0), &second),
        ("old", both(0, 1), &second),
        ("apart", both(1, 1), &mine),
        ("theirs", Standing::OnOriginAlone, &second),
        ("even-longer", Standing::NotOnOrigin, &second),
    ];
    let names = expected.map(|(name, ..)| name.parse::<BranchName>().expect("a branch"));

    let taken = GitCheckouts
        .taken(
            std::slice::from_ref(&clone),
            &machine.project,
            &names.into(),
        )
        .await
        .expect("read");

    assert_eq!(taken.standings[&clone].len(), expected.len());
    for (name, standing, commit) in expected {
        let base: BranchName = name.parse().expect("a branch");
        assert_eq!(taken.standings[&clone][&base], standing, "{name}");
        let from = format!("from-{name}");
        let worktree = machine.worktree(&from, &from, BranchStart::Branch { base });
        GitCheckouts.make(&worktree).await.expect("made");
        assert_eq!(head(&worktree.path), *commit, "{name}");
    }
}

#[tokio::test]
async fn a_branch_that_only_origin_has_is_checked_out() {
    let machine = Machine::new();
    git(&machine.origin, &["branch", "feat/theirs"]);
    git(&machine.at("main"), &["fetch", "--quiet"]);
    let theirs = machine.worktree("theirs", "feat/theirs", BranchStart::Existing);

    // A tag and the branch of another remote have the same name, and git would not know which one is meant.
    let clone = machine.at("main");
    git(&clone, &["remote", "add", "fork", "../../origin"]);
    commit(&clone, "tagged");
    git(&clone, &["update-ref", "refs/tags/feat/theirs", "HEAD"]);
    git(
        &clone,
        &["update-ref", "refs/remotes/fork/feat/theirs", "HEAD"],
    );

    let made = GitCheckouts.make(&theirs).await;

    let commit = head(&machine.origin);
    let branch = BranchOfMade::New;
    assert_eq!(made, Ok(MadeWorktree { commit, branch }));
    assert_eq!(head(&theirs.path), head(&machine.origin));
    assert_eq!(
        git(&theirs.path, &["symbolic-ref", "HEAD"]),
        "refs/heads/feat/theirs"
    );
    let follows = ["config", "--get-regexp", "^branch.feat/theirs"];
    assert_eq!(
        git(&clone, &follows),
        "branch.feat/theirs.remote origin\nbranch.feat/theirs.merge refs/heads/feat/theirs"
    );
}

#[tokio::test]
async fn a_branch_of_the_clone_is_checked_out_and_not_a_tag_of_that_name() {
    let machine = Machine::new();
    let clone = machine.at("main");
    git(&clone, &["branch", "feat/mine"]);
    let commit_of_mine = head(&clone);
    commit(&clone, "tagged");
    git(&clone, &["update-ref", "refs/tags/feat/mine", "HEAD"]);
    let mine = machine.worktree("mine", "feat/mine", BranchStart::Existing);

    let made = GitCheckouts.make(&mine).await;

    let (commit, branch) = (commit_of_mine, BranchOfMade::WasThere);
    assert_eq!(head(&mine.path), commit);
    assert_eq!(made, Ok(MadeWorktree { commit, branch }));
    assert_eq!(
        git(&mine.path, &["symbolic-ref", "HEAD"]),
        "refs/heads/feat/mine"
    );
}

/// The branches of the clone, with what each follows.
fn branches(machine: &Machine) -> String {
    let format = "--format=%(refname:lstrip=2) %(upstream)";
    git(&machine.at("main"), &["for-each-ref", format, "refs/heads"])
}

#[tokio::test]
async fn a_worktree_whose_hook_fails_leaves_nothing() {
    let machine = Machine::new();
    git(&machine.origin, &["branch", "feat/theirs"]);
    let clone = machine.at("main");
    git(&clone, &["fetch", "--quiet"]);
    git(&clone, &["branch", "feat/mine"]);
    let before = branches(&machine);
    let hooks = clone.join(".git/hooks");
    fs::create_dir_all(&hooks).expect("a directory");
    git(
        &clone,
        &["config", "core.hooksPath", hooks.to_str().expect("text")],
    );
    let hook = hooks.join("post-checkout");
    let write_hook = |text: &str| {
        write_program(&hook, text);
    };

    write_hook("#!/bin/sh\nexit 3\n");
    for (path, branch, start) in [
        ("new", "feat/new", BranchStart::DefaultBranch),
        ("theirs", "feat/theirs", BranchStart::Existing),
        ("mine", "feat/mine", BranchStart::Existing),
    ] {
        let failed = GitCheckouts
            .make(&machine.worktree(path, branch, start))
            .await;

        let Err(MakeWorktreeError::NotMade { reason, .. }) = failed else {
            panic!("not made, and nothing of it is there: {failed:?}");
        };
        assert!(reason.contains("`post-checkout` failed"), "{reason}");
        assert!(reason.contains("exit status: 3"), "{reason}");
        assert!(!reason.contains("Preparing"), "{reason}");
        assert!(!machine.at(path).exists());
        assert_eq!(branches(&machine), before);
    }

    write_hook("#!/bin/sh\necho mine > mine\nexit 3\n");
    let new = machine.worktree("new", "feat/new", BranchStart::DefaultBranch);
    let failed = GitCheckouts.make(&new).await;

    assert!(
        matches!(failed, Err(MakeWorktreeError::HalfMade { .. })),
        "{failed:?}"
    );
    assert!(new.path.join("mine").exists());
}

#[tokio::test]
async fn a_worktree_is_taken_back_with_its_branch_unless_something_came_into_it() {
    let machine = Machine::new();
    let clone = machine.at("main");
    // Nothing of it is on a remote, and nothing of it is lost with a branch that starts there.
    commit(&clone, "not pushed");
    git(&clone, &["branch", "feat/mine"]);
    let before = branches(&machine);
    let base = || BranchStart::Branch {
        base: "feat/mine".parse().expect("a branch"),
    };
    let take_back = async |worktree: &WorktreeToMake, work: &dyn Fn(&Path)| {
        let made = GitCheckouts.make(worktree).await.expect("made");
        work(&worktree.path);
        GitCheckouts
            .take_back(worktree, &made, &machine.project)
            .await
    };
    let new = machine.worktree("new", "feat/new", base());
    let mine = machine.worktree("mine", "feat/mine", BranchStart::Existing);

    let taken_back = take_back(&new, &|_| {}).await;
    let of_mine = take_back(&mine, &|_| {}).await;
    let after = branches(&machine);
    let committed = take_back(&new, &|path| commit(path, "mine")).await;

    assert_eq!(taken_back, Ok(()));
    assert_eq!(of_mine, Ok(()));
    assert_eq!(after, before);
    assert!(!mine.path.exists());
    assert!(
        matches!(committed, Err(TakeBackError::Worktree { .. })),
        "{committed:?}"
    );
    assert!(new.path.exists());
}

/// Has `script` run as the hook `name` of the clone `main`.
fn write_hook(machine: &Machine, name: &str, script: &str) {
    let (main, hooks) = (machine.at("main"), machine.at("main/.git/hooks"));
    fs::create_dir_all(&hooks).expect("a directory");
    let path = hooks.to_str().expect("text");
    git(&main, &["config", "core.hooksPath", path]);
    let unset = "unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_PREFIX";
    let hook = format!("#!/bin/sh\n{unset}\n{script}\n");
    write_program(&hooks.join(name), &hook);
}

#[tokio::test]
async fn a_worktree_that_somebody_makes_first_is_theirs_with_its_branch() {
    let machine = Machine::new();
    let (main, new) = (machine.at("main"), machine.at("new"));
    // As soon as our branch is there, and before we have git add the worktree.
    let script = format!(
        "[ \"$1\" = committed ] && [ ! -e '{seen}' ] && grep -q refs/heads/feat/new || exit 0\n\
         touch '{seen}'\n\
         git -C '{main}' worktree add --quiet '{new}' feat/new\n\
         echo mine > '{new}/mine'",
        seen = machine.at("seen").display(),
        main = main.display(),
        new = new.display(),
    );
    write_hook(&machine, "reference-transaction", &script);

    let failed = GitCheckouts
        .make(&machine.worktree("new", "feat/new", BranchStart::DefaultBranch))
        .await;

    let Err(MakeWorktreeError::HalfMade { error, .. }) = &failed else {
        panic!("it says what stays: {failed:?}");
    };
    assert!(
        matches!(**error, TakeBackError::Branch { .. }),
        "{failed:?}"
    );
    assert!(new.join("mine").exists());
    assert_eq!(head(&new), head(&main));
    assert_eq!(git(&new, &["branch", "--show-current"]), "feat/new");
}

#[tokio::test]
async fn a_branch_that_is_checked_out_a_second_time_stays_when_ours_is_taken_back() {
    let machine = Machine::new();
    let second = machine.at("second");
    let script = format!(
        "[ -e '{second}' ] && exit 0\n\
         git -C '{main}' worktree add --quiet --force '{second}' feat/new\n\
         exit 3",
        main = machine.at("main").display(),
        second = second.display(),
    );
    write_hook(&machine, "post-checkout", &script);

    let failed = GitCheckouts
        .make(&machine.worktree("new", "feat/new", BranchStart::DefaultBranch))
        .await;

    let Err(MakeWorktreeError::HalfMade { error, .. }) = &failed else {
        panic!("it says what stays: {failed:?}");
    };
    let error = error.to_string();
    assert!(error.contains(second.to_str().expect("text")), "{error}");
    assert!(!machine.at("new").exists());
    assert_eq!(head(&second), head(&machine.at("main")));
}

#[tokio::test]
async fn a_worktree_with_any_file_that_git_did_not_check_out_is_not_taken_back() {
    let machine = machine_that_ignores();
    for (name, file, reason) in [
        ("one", ".env", "did not check out"),
        ("two", "ignored/deep/file", "did not check out"),
        // Git does not ignore it, so it is work that nobody committed.
        ("three", "mine", "1 files not committed"),
    ] {
        let branch = format!("feat/{name}");
        let worktree = machine.worktree(name, &branch, BranchStart::DefaultBranch);
        let made = GitCheckouts.make(&worktree).await.expect("made");
        let file = worktree.path.join(file);
        fs::create_dir_all(file.parent().expect("a directory")).expect("a directory");
        fs::write(&file, "mine").expect("written");

        let refused = GitCheckouts
            .take_back(&worktree, &made, &machine.project)
            .await;

        let Err(TakeBackError::Worktree { error }) = &refused else {
            panic!("the worktree stays: {refused:?}");
        };
        assert!(error.to_string().contains(reason), "{error}");
        assert!(file.exists());
        assert_eq!(
            git(&worktree.path, &["status", "--porcelain"]).is_empty(),
            name != "three"
        );
        let locked = machine.at(&format!("main/.git/worktrees/{name}/locked"));
        assert!(!locked.exists());

        fs::remove_file(&file).expect("removed");
        let taken_back = GitCheckouts
            .take_back(&worktree, &made, &machine.project)
            .await;
        assert_eq!(taken_back, Ok(()), "an empty directory is no file");
        assert!(!worktree.path.exists());
    }
}

#[tokio::test]
async fn a_worktree_whose_taking_back_was_cut_off_is_not_whole_and_is_made_again() {
    let machine = Machine::new();
    fs::create_dir_all(machine.origin.join("held")).expect("a directory");
    for file in ["held/file", "a"] {
        fs::write(machine.origin.join(file), "text").expect("written");
    }
    fs::write(machine.origin.join(".gitignore"), ".env\n").expect("written");
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    git(&machine.at("main"), &["fetch", "--quiet"]);
    let worktree = machine.worktree("new", "feat/new", BranchStart::DefaultBranch);
    let made = GitCheckouts.make(&worktree).await.expect("made");
    let held = worktree.path.join("held");
    fs::set_permissions(&held, Permissions::from_mode(0o555)).expect("read-only");
    let stopped = GitCheckouts
        .take_back(&worktree, &made, &machine.project)
        .await;
    fs::set_permissions(&held, Permissions::from_mode(0o755)).expect("writable");
    assert!(stopped.is_err() && !worktree.path.join("a").exists());

    let found = GitCheckouts.find(&machine.project, &[]).await.worktrees;
    let new = found.iter().find(|it| it.path == worktree.path);
    assert_eq!(new.map(|it| it.kind), Some(WorktreeKind::HalfRemoved));

    let again = WorktreeToMake {
        start: BranchStart::Existing,
        at_path: AtPath::HalfMade {
            within: machine.project.clone(),
        },
        ..worktree.clone()
    };
    let env = worktree.path.join(".env");
    fs::write(&env, "mine").expect("written");
    let refused = GitCheckouts.make(&again).await;
    assert!(
        matches!(refused, Err(MakeWorktreeError::NotMade { .. })),
        "{refused:?}"
    );
    assert!(env.exists());

    fs::remove_file(&env).expect("removed");
    let made = GitCheckouts.make(&again).await;
    assert!(made.is_ok(), "{made:?}");
    assert!(worktree.path.join("a").exists() && held.join("file").exists());
    let found = GitCheckouts.find(&machine.project, &[]).await.worktrees;
    let new = found.iter().find(|it| it.path == worktree.path);
    assert_eq!(new.map(|it| it.kind), Some(WorktreeKind::Linked));
}

#[tokio::test]
async fn a_worktree_that_was_whole_when_its_daemon_ended_is_kept_as_it_is() {
    let machine = Machine::new();
    let path = machine.make("new", "feat/new").await;
    let lock = machine.at("main/.git/worktrees/new/locked");
    fs::write(&lock, "komrade is making it: 1").expect("written");
    fs::write(path.join("of-a-hook"), "text").expect("written");
    let again = WorktreeToMake {
        at_path: AtPath::HalfMade {
            within: machine.project.clone(),
        },
        ..machine.worktree("new", "feat/new", BranchStart::Existing)
    };

    let made = GitCheckouts.make(&again).await;

    let (commit, branch) = (head(&path), BranchOfMade::WasThere);
    assert_eq!(made, Ok(MadeWorktree { commit, branch }));
    assert!(path.join("of-a-hook").exists() && !lock.exists());
}

#[tokio::test]
async fn a_worktree_is_made_in_a_clone_that_is_hidden_in_its_directory() {
    let machine = Machine::new();
    let around = machine.at("around");
    fs::create_dir_all(&around).expect("a directory");
    git(
        &around,
        &["clone", "--quiet", "--bare", "../../origin", ".bare"],
    );
    fs::write(around.join(".git"), "gitdir: ./.bare\n").expect("written");
    let worktree = WorktreeToMake {
        clone: around.clone(),
        ..machine.worktree("around/authz", "feat/authz", BranchStart::DefaultBranch)
    };

    GitCheckouts.make(&worktree).await.expect("made");

    let found = GitCheckouts.find(&around, &[]).await.worktrees;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path, worktree.path);
}

#[tokio::test]
async fn a_worktree_that_cannot_be_made_says_what_is_in_its_way() {
    let machine = Machine::new();
    let taken = machine.make("authz", "feat/authz").await;
    let branch = |name: &str| name.parse().expect("a branch");

    for (worktree, error) in [
        (
            machine.worktree("authz", "feat/other", BranchStart::DefaultBranch),
            MakeWorktreeError::PathTaken { path: taken },
        ),
        (
            machine.worktree("other", "feat/authz", BranchStart::DefaultBranch),
            MakeWorktreeError::BranchTaken {
                branch: branch("feat/authz"),
            },
        ),
        (
            machine.worktree("other", "feat/gone", BranchStart::Existing),
            MakeWorktreeError::NoBranch {
                branch: branch("feat/gone"),
            },
        ),
        (
            machine.worktree(
                "other",
                "feat/other",
                BranchStart::Branch {
                    base: branch("feat/gone"),
                },
            ),
            MakeWorktreeError::NoBranch {
                branch: branch("feat/gone"),
            },
        ),
    ] {
        assert_eq!(GitCheckouts.make(&worktree).await, Err(error));
        assert!(!machine.at("other").exists());
    }
}

#[tokio::test]
async fn a_worktree_that_failed_leaves_no_branch_and_can_be_made_again() {
    let machine = Machine::new();
    fs::write(machine.at("file"), "text").expect("written");
    let below_a_file = machine.worktree("file/authz", "feat/authz", BranchStart::DefaultBranch);

    let failed = GitCheckouts.make(&below_a_file).await;

    assert!(
        matches!(failed, Err(MakeWorktreeError::NotMade { .. })),
        "{failed:?}"
    );
    machine.make("authz", "feat/authz").await;
}

#[tokio::test]
async fn a_worktree_with_work_that_is_nowhere_else_is_only_removed_when_told_to_lose_it() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    commit(&path, "on a branch that follows none");
    fs::write(path.join("new"), "text").expect("written");
    let work = WorkToLose {
        uncommitted: 1,
        unpushed: 1,
        only_tagged: 0,
    };

    assert_eq!(
        GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await
            .map(|at| at.work),
        Ok(work)
    );
    assert_eq!(
        GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
            .await,
        Err(RemoveWorktreeError::WorkWouldBeLost {
            path: path.clone(),
            work
        })
    );
    assert!(path.join("new").exists());

    assert_eq!(
        GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::LoseIt), &machine.project)
            .await,
        Ok(())
    );
    assert!(!path.exists());
}

#[tokio::test]
async fn a_worktree_whose_work_is_pushed_is_removed_and_its_branch_stays() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    commit(&path, "pushed");
    git(&path, &["push", "--quiet", "origin", "feat/authz"]);

    assert_eq!(
        GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await
            .map(|at| at.work),
        Ok(WorkToLose::default())
    );
    let removed = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;
    let again = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;

    assert_eq!((removed, again), (Ok(()), Ok(())));
    assert_eq!(
        GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await
            .map(|at| at.work),
        Ok(WorkToLose::default())
    );
    assert!(!path.exists());
    let main = machine.at("main");
    assert_eq!(
        git(&main, &["branch", "--list", "feat/authz"]),
        "feat/authz"
    );
    assert_eq!(git(&main, &["worktree", "list"]).lines().count(), 1);
}

#[tokio::test]
async fn neither_a_clone_nor_a_directory_that_is_no_worktree_is_removed() {
    let machine = Machine::new();
    let (clone, plain) = (machine.at("main"), machine.at("main/src"));
    fs::create_dir_all(&plain).expect("a directory");

    let removed = GitCheckouts
        .remove(&to_remove(&clone, IfWorkIsLost::LoseIt), &machine.project)
        .await;
    assert_eq!(
        removed,
        Err(RemoveWorktreeError::IsClone {
            path: clone.clone()
        })
    );
    let work = GitCheckouts
        .work_in(&plain, &machine.project, &BTreeMap::new())
        .await
        .map(|at| at.work);
    let removed = GitCheckouts
        .remove(&to_remove(&plain, IfWorkIsLost::LoseIt), &machine.project)
        .await;
    assert_eq!((work, removed), (Ok(WorkToLose::default()), Ok(())));
    assert!(clone.join(".git").is_dir() && plain.is_dir());
}

#[tokio::test]
async fn a_worktree_that_its_clone_does_not_know_is_only_removed_when_told_to_lose_it() {
    let machine = Machine::new();
    let path = machine.make("authz", "feat/authz").await;
    fs::remove_dir_all(machine.at("main/.git/worktrees/authz")).expect("removed");

    let refused = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;
    assert!(
        matches!(refused, Err(RemoveWorktreeError::NotRemoved { .. })),
        "{refused:?}"
    );
    assert!(path.exists());

    assert_eq!(
        GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::LoseIt), &machine.project)
            .await,
        Ok(())
    );
    assert!(!path.exists());
}

#[tokio::test]
async fn the_branches_of_a_clone_and_of_its_origin_are_taken_and_what_is_in_the_directory() {
    let machine = Machine::new();
    git(&machine.origin, &["branch", "feat/theirs"]);
    git(&machine.at("main"), &["fetch", "--quiet"]);
    machine.make("0.19/authz", "feat/authz").await;
    let clone = machine.at("main");
    let names = |names: BTreeSet<String>| names.into_iter().collect::<Vec<_>>();

    let taken = GitCheckouts
        .taken(
            std::slice::from_ref(&clone),
            &machine.project,
            &BTreeSet::new(),
        )
        .await
        .expect("read");
    let no_folder = GitCheckouts
        .taken(&[], &machine.at("0.20"), &BTreeSet::new())
        .await;
    let no_clone = GitCheckouts
        .taken(&[machine.at("gone")], &machine.project, &BTreeSet::new())
        .await;

    assert_eq!(
        names(
            taken.branches[&clone]
                .iter()
                .map(ToString::to_string)
                .collect()
        ),
        ["feat/authz", "feat/theirs", "main"]
    );
    assert_eq!(names(taken.entries), ["0.19", "main"]);
    let checked_out = [
        ("feat/authz", machine.at("0.19/authz")),
        ("main", clone.clone()),
    ];
    assert_eq!(
        taken.checked_out[&clone],
        checked_out
            .map(|(name, path)| (name.parse().expect("a branch"), path))
            .into()
    );
    assert_eq!(no_folder, Ok(Taken::default()));
    assert!(no_clone.is_err());
}

#[tokio::test]
async fn a_branch_is_checked_out_wherever_its_worktree_is_and_one_whose_worktree_is_gone_too() {
    let machine = Machine::new();
    let clone = machine.at("main");
    git(&clone, &["worktree", "add", "-q", "../../away", "-b", "a"]);
    let (away, bare) = (machine.at("../away"), machine.at("bare.git"));
    let away = away.canonicalize().expect("a path");
    git(
        &machine.project,
        &["clone", "-q", "--bare", "main", "bare.git"],
    );

    let clones = [away.clone(), bare.clone()];
    let there = GitCheckouts
        .taken(&clones, &machine.project, &BTreeSet::new())
        .await;
    fs::remove_dir_all(&away).expect("removed");
    let clones = [clone.clone()];
    let gone = GitCheckouts
        .taken(&clones, &machine.project, &BTreeSet::new())
        .await;

    let expected = [("a", away.clone()), ("main", clone.clone())]
        .map(|(name, path)| (name.parse().expect("a branch"), path))
        .into();
    let there = there.expect("read").checked_out;
    assert_eq!(there[&away], expected);
    assert_eq!(there[&bare], [].into());
    assert_eq!(gone.expect("read").checked_out[&clone], expected);
}

#[tokio::test]
async fn the_directory_above_the_worktrees_goes_once_nothing_is_in_it() {
    let machine = Machine::new();
    let above = machine.at("fix-links");
    fs::create_dir_all(&above).expect("a directory");
    fs::write(above.join("notes"), "text").expect("written");

    let reason = async || {
        let left = GitCheckouts.remove_if_empty(&above).await?;
        assert_eq!(left.path, above);
        Some(left.reason)
    };
    assert_eq!(reason().await.as_deref(), Some("it holds `notes`"));
    for name in ["a", "b", "c"] {
        fs::write(above.join(name), "text").expect("written");
    }
    let many = "it holds `a`, `b`, `c` and 1 more";
    assert_eq!(reason().await.as_deref(), Some(many));
    assert!(above.join("notes").exists());

    for name in ["a", "b", "c", "notes"] {
        fs::remove_file(above.join(name)).expect("removed");
    }
    assert_eq!(reason().await, None);
    assert!(!above.exists());
    assert_eq!(reason().await, None, "it is gone already");
}

#[tokio::test]
async fn a_clone_that_is_there_is_the_one_and_anything_else_is_in_its_way() {
    let machine = Machine::new();
    let main = machine.at("main");
    git(
        &main,
        &[
            "remote",
            "set-url",
            "origin",
            "git@github.com:acme/platform.git",
        ],
    );
    fs::create_dir_all(machine.at("docs")).expect("a directory");
    let url = |text: &str| text.parse().expect("a URL");

    let platform = GitCheckouts
        .make_clone(&url("https://github.com/acme/platform"), &main)
        .await;
    assert_eq!(platform, Ok(Some("main".parse().expect("a branch"))));

    for path in [main, machine.at("docs")] {
        let docs = GitCheckouts
            .make_clone(&url("https://github.com/acme/docs"), &path)
            .await;
        assert_eq!(docs, Err(MakeCloneError::PathTaken { path }));
    }
}

fn whole(path: &Path, if_work_is_lost: IfWorkIsLost, named_too: &[&Path]) -> CloneToRemove {
    CloneToRemove {
        path: path.into(),
        if_work_is_lost,
        named: named(named_too),
    }
}

/// Everything in `directory`, by name.
fn names_in(directory: &Path) -> Vec<String> {
    let entries = fs::read_dir(directory).expect("a directory");
    let mut names: Vec<_> = entries
        .map(|entry| entry.expect("an entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_whole_clone_goes_with_what_was_named_and_leaves_nothing_of_it_behind() {
    let machine = Machine::new();
    let main = machine.at("main");
    let authz = machine.make("authz", "feat/authz").await;
    commit(&authz, "on a branch that is not pushed");
    fs::write(main.join("notes"), "text").expect("written");
    let nested = main.join("nested");
    repository_at(&nested);

    let read = GitCheckouts
        .work_in_clone(&main, &machine.project, &BTreeMap::new())
        .await
        .expect("it is read");
    let remove = |clone: CloneToRemove| {
        let within = machine.project.clone();
        async move { GitCheckouts.remove_clone(&clone, &within).await }
    };
    let lose = IfWorkIsLost::LoseIt;
    let refused = [
        remove(whole(&main, IfWorkIsLost::Refuse, &[&nested, &authz])).await,
        remove(whole(&main, lose, &[&authz])).await,
        remove(whole(&main, lose, &[&nested])).await,
    ];
    let after_the_refusals = names_in(&machine.project);
    let removed = remove(whole(&main, lose, &[&nested, &authz])).await;

    assert_eq!(read.path, main);
    assert_eq!(read.head, None);
    assert_eq!(
        read.work.unpushed, 1,
        "the branch of its worktree is its own"
    );
    assert!(read.work.uncommitted > 0);
    assert_eq!(read.nested.len(), 1);
    assert_eq!(read.worktrees, named(&[&authz]));
    assert!(matches!(
        &refused,
        [
            Err(RemoveWorktreeError::WorkWouldBeLost { .. }),
            Err(RemoveWorktreeError::HoldsRepository { .. }),
            Err(RemoveWorktreeError::NotRemoved { .. }),
        ]
    ));
    assert_eq!(after_the_refusals, ["authz", "main"]);
    assert_eq!(removed, Ok(None));
    assert_eq!(names_in(&machine.project), ["authz"]);
}

#[tokio::test]
async fn only_a_clone_is_removed_as_one() {
    let machine = Machine::new();
    let authz = machine.make("authz", "feat/authz").await;
    let link = machine.at("link");
    symlink(machine.at("main"), &link).expect("a link");

    for path in [&authz, &link, &machine.at("gone")] {
        let clone = whole(path, IfWorkIsLost::LoseIt, &[]);
        let removed = GitCheckouts.remove_clone(&clone, &machine.project).await;
        assert!(removed.is_err(), "{}", path.display());
        let read = GitCheckouts
            .work_in_clone(path, &machine.project, &BTreeMap::new())
            .await;
        assert!(read.is_err(), "{}", path.display());
    }
    assert_eq!(names_in(&machine.project), ["authz", "link", "main"]);
}

#[tokio::test]
async fn only_build_directories_that_git_ignores_and_has_no_file_of_are_measured_and_cleaned() {
    let machine = Machine::new();
    fs::write(
        machine.origin.join(".gitignore"),
        "target/\n/web/node_modules/\n",
    )
    .expect("written");
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    let main = machine.at("main");
    git(&main, &["pull", "--quiet"]);
    let build = |path: &str| {
        let directory = main.join(path);
        fs::create_dir_all(&directory).expect("a directory");
        fs::write(directory.join("out"), "12345").expect("written");
    };
    build("target/debug");
    build("web/node_modules/pkg");
    build("docs/node_modules");
    build("held/target");
    git(&main, &["add", "--force", "held/target/out"]);
    repository_at(&main.join("nested"));
    build("nested/target");
    symlink(main.join("docs"), main.join("web/target")).expect("a link");

    let measured = GitCheckouts.measure_build_directories(&main).await;
    let cleaned = GitCheckouts.clean_build_directories(&main).await;
    let after = GitCheckouts.measure_build_directories(&main).await;
    let nowhere = GitCheckouts.clean_build_directories(&machine.project).await;

    let built = |path: &str| BuildDirectory {
        path: path.into(),
        bytes: 5,
    };
    assert_eq!(
        measured,
        Ok(vec![built("target"), built("web/node_modules")])
    );
    assert_eq!(
        cleaned,
        Ok(Cleaned {
            bytes: 10,
            kept: BTreeSet::new(),
        })
    );
    assert_eq!(after, Ok(vec![]));
    assert!(nowhere.is_err());
    assert!(!main.join("target").exists());
    assert!(!main.join("web/node_modules").exists());
    for stays in [
        "docs/node_modules",
        "held/target",
        "nested/target",
        "web/target",
    ] {
        assert!(
            main.join(stays).join("out").exists() || main.join(stays).is_symlink(),
            "{stays}"
        );
    }
}

#[tokio::test]
async fn a_build_directory_with_a_repository_in_it_stays_and_is_told() {
    let machine = Machine::new();
    fs::write(machine.origin.join(".gitignore"), "target/\n").expect("written");
    git(&machine.origin, &["add", "--all"]);
    commit(&machine.origin, "files");
    let main = machine.at("main");
    git(&main, &["pull", "--quiet"]);
    let holds = |package: &str| {
        let target = main.join(package).join("target");
        fs::create_dir_all(&target).expect("a directory");
        fs::write(target.join("out"), "12345").expect("written");
        target
    };
    let with_a_clone = holds("a");
    repository_at(&with_a_clone.join("deep/r"));
    let with_a_worktree = holds("b");
    let worktree = with_a_worktree.join("wt");
    let worktree = worktree.to_str().expect("a path");
    git(&main, &["worktree", "add", "--quiet", worktree]);
    let with_a_bare_one = holds("c");
    git(&with_a_bare_one, &["init", "--quiet", "--bare", "r.git"]);
    let unsearched = holds("d");
    let closed = unsearched.join("closed");
    fs::create_dir(&closed).expect("a directory");
    fs::set_permissions(&closed, Permissions::from_mode(0o000)).expect("closed");
    let itself_one = holds("e");
    repository_at(&itself_one);
    let built = holds("f");

    let measured = GitCheckouts.measure_build_directories(&main).await;
    let cleaned = GitCheckouts.clean_build_directories(&main).await;
    fs::set_permissions(&closed, Permissions::from_mode(0o755)).expect("open");

    let kept = [
        &*with_a_clone,
        &with_a_worktree,
        &with_a_bare_one,
        &unsearched,
        &itself_one,
    ];
    assert_eq!(
        measured,
        Ok(vec![BuildDirectory {
            path: "f/target".into(),
            bytes: 5,
        }])
    );
    assert_eq!(
        cleaned,
        Ok(Cleaned {
            bytes: 5,
            kept: named(&kept),
        })
    );
    assert!(kept.iter().all(|target| target.join("out").exists()));
    assert!(!built.exists());
}

async fn read_clone(machine: &Machine) -> Result<WorkAt, ReadWorktreeError> {
    let main = machine.at("main");
    GitCheckouts
        .work_in_clone(&main, &machine.project, &BTreeMap::new())
        .await
}

#[tokio::test]
async fn a_worktree_in_the_git_directory_of_a_clone_is_told_and_has_to_be_named() {
    let machine = Machine::new();
    let main = machine.at("main");
    git(&main, &["worktree", "add", "--quiet", ".git/wt"]);
    let hidden = main.join(".git/wt");
    fs::write(hidden.join("mine"), "text").expect("written");

    let read = read_clone(&machine).await.expect("it is read");
    let clone = whole(&main, IfWorkIsLost::LoseIt, &[]);
    let removed = GitCheckouts.remove_clone(&clone, &machine.project).await;

    assert_eq!(read.worktrees, BTreeSet::new());
    assert_eq!(
        read.nested,
        [Nested {
            path: hidden.clone(),
            work: Ok(work(1, 0)),
        }]
    );
    assert_eq!(
        removed,
        Err(RemoveWorktreeError::HoldsRepository {
            path: main,
            repository: hidden.clone(),
        })
    );
    assert!(hidden.join("mine").exists());
}

const FROM_DISK: [&str; 4] = ["-c", "protocol.file.allow=always", "submodule", "--quiet"];

/// A machine whose repository has the submodule `lib`.
fn machine_with_a_submodule() -> Machine {
    let machine = Machine::new();
    let lib = machine.project.with_file_name("lib");
    fs::create_dir_all(&lib).expect("a directory");
    git(&lib, &["init", "--quiet", "--initial-branch", "main"]);
    commit(&lib, "a library");
    let url = lib.to_str().expect("a path");
    let add = [&FROM_DISK[..], &["add", url, "lib"]].concat();
    git(&machine.origin, &add);
    commit(&machine.origin, "files");
    git(&machine.at("main"), &["fetch", "--quiet"]);
    machine
}

#[tokio::test]
async fn a_commit_in_a_submodule_that_is_not_checked_out_any_more_is_work() {
    let update = [&FROM_DISK[..], &["update", "--init"]].concat();
    for is_in_the_index in [true, false] {
        let machine = machine_with_a_submodule();
        let main = machine.at("main");
        git(&main, &["merge", "--quiet", "--ff-only", "origin/main"]);
        let authz = machine.make("authz", "feat/authz").await;
        for checkout in [&main, &authz] {
            git(checkout, &update);
        }
        let pushed = read_clone(&machine).await.expect("it is read");
        for checkout in [&main, &authz] {
            commit(&checkout.join("lib"), "nowhere else");
        }
        let checked_out = read_clone(&machine).await.expect("it is read");
        for checkout in [&main, &authz] {
            if is_in_the_index {
                git(
                    checkout,
                    &["submodule", "--quiet", "deinit", "--force", "lib"],
                );
            } else {
                git(checkout, &["reset", "--quiet", "--hard", "HEAD~1"]);
                fs::remove_dir_all(checkout.join("lib")).expect("removed");
            }
        }

        let clone = read_clone(&machine).await.expect("it is read");
        let of_clone = GitCheckouts
            .remove_clone(
                &whole(&main, IfWorkIsLost::Refuse, &[&authz]),
                &machine.project,
            )
            .await;
        let of_worktree = GitCheckouts
            .remove(&to_remove(&authz, IfWorkIsLost::Refuse), &machine.project)
            .await;

        assert_eq!(pushed.work, WorkToLose::default());
        // The one of its worktree is in its git directory too.
        assert_eq!(checked_out.work, work(1, 2));
        assert_eq!(clone.work, work(0, 2), "in the index: {is_in_the_index}");
        assert_eq!(clone.nested, []);
        assert_eq!(
            of_clone,
            Err(RemoveWorktreeError::WorkWouldBeLost {
                path: main,
                work: work(0, 2),
            })
        );
        assert_eq!(
            of_worktree,
            Err(RemoveWorktreeError::WorkWouldBeLost {
                path: authz.clone(),
                work: work(0, 1),
            })
        );
        assert!(authz.exists());
    }
}

#[tokio::test]
async fn the_worktrees_of_a_clone_that_cannot_be_read_are_told_and_it_stays_when_they_cannot() {
    let machine = Machine::new();
    let main = machine.at("main");
    let authz = machine.make("authz", "feat/authz").await;
    let objects = main.join(".git/objects");
    fs::remove_dir_all(&objects).expect("removed");
    fs::create_dir(&objects).expect("a directory");

    let without_objects = read_clone(&machine).await;
    let lose = |named: &[&Path]| whole(&main, IfWorkIsLost::LoseIt, named);
    let not_named = GitCheckouts
        .remove_clone(&lose(&[]), &machine.project)
        .await;
    fs::write(main.join(".git/HEAD"), "nothing").expect("written");
    let without_head = read_clone(&machine).await;
    let not_listed = GitCheckouts
        .remove_clone(&lose(&[&authz]), &machine.project)
        .await;

    let Err(ReadWorktreeError::NotRead { worktrees, .. }) = without_objects else {
        panic!("its worktrees are listed: {without_objects:?}");
    };
    assert_eq!(worktrees, named(&[&authz]));
    assert!(
        matches!(without_head, Err(ReadWorktreeError::Stays { .. })),
        "{without_head:?}"
    );
    for removed in [not_named, not_listed] {
        assert!(
            matches!(removed, Err(RemoveWorktreeError::NotRemoved { .. })),
            "{removed:?}"
        );
    }
    assert_eq!(names_in(&machine.project), ["authz", "main"]);
}

#[tokio::test]
async fn the_worktrees_of_a_repository_in_a_clone_or_a_worktree_are_told_and_have_to_be_named() {
    let machine = machine_that_ignores();
    let main = machine.at("main");
    git(&main, &["pull", "--quiet"]);
    let authz = machine.make("authz", "feat/authz").await;
    for (path, is_bare) in [(&main, false), (&main, true), (&authz, false)] {
        let vendor = path.join("ignored/vendor/lib");
        repository_at(&vendor);
        let nested = if is_bare {
            let bare = path.join("ignored/vendor/lib.git");
            let target = bare.to_str().expect("a path");
            git(&vendor, &["clone", "--quiet", "--bare", ".", target]);
            fs::remove_dir_all(&vendor).expect("removed");
            bare
        } else {
            vendor
        };
        let fix = machine.at("lib-fix");
        let target = fix.to_str().expect("a path");
        git(
            &nested,
            &["worktree", "add", "--quiet", "-b", "fix", target],
        );
        // It goes with the repository, and is told as nested.
        let inside = path.join("ignored/inside");
        let target = inside.to_str().expect("a path");
        git(&nested, &["worktree", "add", "--quiet", "--detach", target]);
        // The clone has a worktree of its own.
        let own: &[&Path] = if *path == main { &[&authz] } else { &[] };
        let all = [own, &[&nested, &inside, &fix]].concat();
        let (kept, head) = (nested.join("HEAD"), nested.join(".git/HEAD"));
        let head = if is_bare { kept } else { head };

        let read = read_either(&machine, path).await.expect("it is read");
        let not_named = remove_either(&machine, path, &all[..all.len() - 1]).await;
        let before = fs::read(&head).expect("read");
        fs::write(&head, "nothing").expect("written");
        let not_listed = read_either(&machine, path).await;
        let not_listed_then = remove_either(&machine, path, &all).await;
        fs::write(&head, before).expect("written");

        assert_eq!(read.worktrees, named(&[own, &[&fix]].concat()));
        assert!(
            matches!(not_listed, Err(ReadWorktreeError::Stays { .. })),
            "{not_listed:?}"
        );
        for refused in [not_named, not_listed_then] {
            assert!(
                matches!(refused, Err(RemoveWorktreeError::NotRemoved { .. })),
                "{refused:?}"
            );
        }
        assert!(nested.exists() && inside.exists());
        if *path == authz {
            assert_eq!(remove_either(&machine, path, &all).await, Ok(()));
            assert!(!path.exists() && fix.join(".git").exists());
        }
        for left in [&nested, &inside, &fix] {
            if left.exists() {
                fs::remove_dir_all(left).expect("removed");
            }
        }
    }
}

#[tokio::test]
async fn the_worktrees_of_a_submodule_are_told_and_have_to_be_named() {
    let update = [&FROM_DISK[..], &["update", "--init"]].concat();
    let deinit = ["submodule", "--quiet", "deinit", "--force", "lib"];
    for is_checked_out in [true, false] {
        let machine = machine_with_a_submodule();
        let main = machine.at("main");
        git(&main, &["merge", "--quiet", "--ff-only", "origin/main"]);
        let authz = machine.make("authz", "feat/authz").await;
        let [of_main, of_authz] = ["of-main", "of-authz"].map(|name| machine.at(name));
        for (checkout, fix) in [(&main, &of_main), (&authz, &of_authz)] {
            git(checkout, &update);
            let target = fix.to_str().expect("a path");
            let add = ["worktree", "add", "--quiet", "--detach", target];
            git(&checkout.join("lib"), &add);
            if !is_checked_out {
                git(checkout, &deinit);
            }
        }

        let worktree = read_either(&machine, &authz).await.expect("it is read");
        let clone = read_either(&machine, &main).await.expect("it is read");
        let worktree_stays = remove_either(&machine, &authz, &[]).await;
        let clone_stays = remove_either(&machine, &main, &[&authz, &of_main]).await;
        let worktree_goes = remove_either(&machine, &authz, &[&of_authz]).await;

        assert_eq!(worktree.worktrees, named(&[&of_authz]));
        assert_eq!(clone.worktrees, named(&[&authz, &of_main, &of_authz]));
        for refused in [worktree_stays, clone_stays] {
            assert!(
                matches!(refused, Err(RemoveWorktreeError::NotRemoved { .. })),
                "{refused:?}"
            );
        }
        assert_eq!(worktree_goes, Ok(()), "checked out: {is_checked_out}");
        assert!(main.exists() && !authz.exists());
    }
}

/// Reads the clone or the linked worktree at `path`.
async fn read_either(machine: &Machine, path: &Path) -> Result<WorkAt, ReadWorktreeError> {
    if path.join(".git").is_dir() {
        GitCheckouts
            .work_in_clone(path, &machine.project, &BTreeMap::new())
            .await
    } else {
        GitCheckouts
            .work_in(path, &machine.project, &BTreeMap::new())
            .await
    }
}

/// Removes the clone or the linked worktree at `path`, whose work may be lost, with what is `named_too`.
async fn remove_either(
    machine: &Machine,
    path: &Path,
    named_too: &[&Path],
) -> Result<(), RemoveWorktreeError> {
    let lose = IfWorkIsLost::LoseIt;
    if path.join(".git").is_dir() {
        let clone = whole(path, lose, named_too);
        let removed = GitCheckouts.remove_clone(&clone, &machine.project).await;
        return removed.map(|_| ());
    }
    let worktree = WorktreeToRemove {
        named: named(named_too),
        ..to_remove(path, lose)
    };
    GitCheckouts.remove(&worktree, &machine.project).await
}

#[tokio::test]
async fn a_removed_clone_says_what_could_not_be_deleted_and_where_that_is() {
    let machine = Machine::new();
    let main = machine.at("main");
    let held = main.join("held");
    fs::create_dir_all(&held).expect("a directory");
    fs::write(held.join("file"), "text").expect("written");
    fs::set_permissions(&held, Permissions::from_mode(0o555)).expect("read-only");

    let clone = whole(&main, IfWorkIsLost::LoseIt, &[]);
    let removed = GitCheckouts.remove_clone(&clone, &machine.project).await;

    let left = removed.expect("it is gone").expect("not all of it");
    assert!(!main.exists());
    let held = left.path.join("clone/held");
    assert!(held.join("file").exists());
    assert!(!left.reason.is_empty());
    fs::set_permissions(&held, Permissions::from_mode(0o755)).expect("writable");
}

#[tokio::test]
async fn a_path_is_resolved_through_every_link_also_when_its_end_is_not_there() {
    let machine = Machine::new();
    let link = machine.project.with_file_name("link");
    symlink(&machine.project, &link).expect("a link");
    let paths = [
        link.join("main"),
        link.join("gone/deep"),
        machine.at("main"),
    ];

    let resolved = GitCheckouts.resolve(&paths.clone().into()).await;

    let [through, gone, plain] = paths;
    assert_eq!(
        resolved,
        [
            (through, machine.at("main")),
            (gone, machine.at("gone/deep")),
            (plain, machine.at("main")),
        ]
        .into()
    );
}

#[tokio::test]
async fn a_stash_a_detached_commit_and_a_locked_worktree_hold_a_clone_back() {
    let machine = Machine::new();
    let main = machine.at("main");
    fs::write(main.join("notes"), "text").expect("written");
    git(&main, &["add", "notes"]);
    git(&main, &["stash", "--quiet"]);
    git(&main, &["switch", "--quiet", "--detach"]);
    commit(&main, "on no branch");
    let locked = machine.make("locked", "feat/locked").await;
    git(&main, &["worktree", "lock", "../locked"]);
    let gone = machine.make("gone", "feat/gone").await;
    for worktree in [&locked, &gone] {
        fs::remove_dir_all(worktree).expect("removed");
    }

    let read = read_clone(&machine).await.expect("it is read");
    let remove = async |if_work_is_lost, named: &[&Path]| {
        let clone = whole(&main, if_work_is_lost, named);
        GitCheckouts.remove_clone(&clone, &machine.project).await
    };
    let with_work = remove(IfWorkIsLost::Refuse, &[&locked]).await;
    let not_named = remove(IfWorkIsLost::LoseIt, &[]).await;
    let is_kept = main.exists();
    let removed = remove(IfWorkIsLost::LoseIt, &[&locked]).await;

    // A stash is two commits.
    assert_eq!(read.work, work(0, 3));
    assert_eq!(
        read.worktrees,
        named(&[&locked]),
        "its disk may only be away"
    );
    assert_eq!(
        with_work,
        Err(RemoveWorktreeError::WorkWouldBeLost {
            path: main.clone(),
            work: work(0, 3),
        })
    );
    assert!(
        matches!(not_named, Err(RemoveWorktreeError::NotRemoved { .. })),
        "{not_named:?}"
    );
    assert!(is_kept);
    assert_eq!(removed, Ok(None));
    assert!(!main.exists());
}

#[tokio::test]
async fn the_files_of_a_worktree_that_lost_its_git_link_stay_and_git_goes_on_listing_it() {
    let machine = Machine::new();
    let around = machine.at("around");
    fs::create_dir_all(&around).expect("a directory");
    git(
        &around,
        &["clone", "--quiet", "--bare", "../../origin", ".bare"],
    );
    fs::write(around.join(".git"), "gitdir: ./.bare\n").expect("written");
    let all = "+refs/heads/*:refs/remotes/origin/*";
    git(&around, &["config", "remote.origin.fetch", all]);
    git(&around, &["fetch", "--quiet"]);
    let make = async |name: &str| {
        let worktree = WorktreeToMake {
            clone: around.clone(),
            path: around.join(name),
            ..machine.worktree(name, name, BranchStart::DefaultBranch)
        };
        GitCheckouts.make(&worktree).await.expect("made");
        worktree.path
    };
    let (whole, left, empty) = (make("whole").await, make("left").await, make("empty").await);
    fs::remove_file(left.join(".git")).expect("removed");
    fs::write(left.join("mine"), "text").expect("written");
    fs::remove_dir_all(&empty).expect("removed");
    fs::create_dir(&empty).expect("a directory");

    // Within the directory of its project, and within one from which its clone is not found.
    let elsewhere = machine.at("main");
    for within in [&around, &elsewhere] {
        let work = GitCheckouts.work_in(&left, within, &BTreeMap::new()).await;
        let removed = GitCheckouts
            .remove(&to_remove(&left, IfWorkIsLost::LoseIt), within)
            .await;
        assert!(
            matches!(&work, Err(ReadWorktreeError::WithoutGit { path }) if *path == left),
            "{work:?}"
        );
        assert!(
            matches!(&removed, Err(RemoveWorktreeError::WithoutGit { path }) if *path == left),
            "{removed:?}"
        );
    }
    let refuse = |path: &Path| to_remove(path, IfWorkIsLost::Refuse);
    assert_eq!(GitCheckouts.remove(&refuse(&empty), &around).await, Ok(()));
    assert_eq!(GitCheckouts.remove(&refuse(&whole), &around).await, Ok(()));

    assert!(left.join("mine").exists());
    assert!(!empty.exists() && !whole.exists());

    // Its branch counts as checked out there, until I have git forget it.
    let again = WorktreeToMake {
        clone: around.clone(),
        path: around.join("again"),
        ..machine.worktree("again", "left", BranchStart::Existing)
    };
    let while_listed = GitCheckouts.make(&again).await;
    assert!(
        matches!(&while_listed, Err(MakeWorktreeError::NotMade { reason, .. }) if reason.contains("left")),
        "{while_listed:?}"
    );
    assert!(!again.path.exists());
    git(&around, &["worktree", "prune"]);
    GitCheckouts.make(&again).await.expect("made");
}

/// The clone at `from`, moved to `to`. The system may still tell of what was written to an index before it is watched, and
/// names it by where it was then: a watch at `to` hears of nothing but what is written from now on.
fn moved(from: &Path, to: PathBuf) -> PathBuf {
    fs::rename(from, &to).expect("moved");
    to
}

/// Fails when the index is not told to have changed.
async fn is_told(index: &mut impl WorktreeIndex) {
    let told = tokio::time::timeout(Duration::from_secs(60), index.changed()).await;
    told.expect("the index changed");
}

#[tokio::test]
async fn the_files_of_a_worktree_are_those_in_its_index_and_a_link_is_one_of_them() {
    let machine = Machine::new();
    let main = machine.at("main");
    fs::create_dir_all(main.join("src")).expect("a directory");
    for path in [".gitignore", "src/lib.rs", "out.log", "not-added"] {
        fs::write(main.join(path), "*.log\n").expect("written");
    }
    symlink("/etc", main.join("elsewhere")).expect("a link");
    git(&main, &["add", ".gitignore", "src", "elsewhere"]);
    let main = moved(&main, machine.at("moved"));

    let mut index = GitCheckouts.index(&main).await.expect("opened");
    let before = index.files().await.expect("read");
    git(&main, &["add", "not-added"]);
    is_told(&mut index).await;
    let after = index.files().await.expect("read");
    let nowhere = GitCheckouts.index(&machine.project).await;

    assert_eq!(before.paths, [".gitignore", "elsewhere", "src/lib.rs"]);
    assert_eq!(before.left_out, 0);
    assert_eq!(
        after.paths,
        [".gitignore", "elsewhere", "not-added", "src/lib.rs"]
    );
    assert!(nowhere.is_err());
}

#[tokio::test]
async fn the_index_of_a_linked_worktree_is_its_own() {
    let machine = Machine::new();
    let main = machine.at("main");
    git(&main, &["worktree", "add", "--quiet", "../authz"]);
    let authz = machine.at("authz");
    // The index of the worktree is in the git directory of the clone.
    let main = moved(&main, machine.at("moved"));
    git(&main, &["worktree", "repair"]);
    let mut index = GitCheckouts.index(&authz).await.expect("opened");

    fs::write(authz.join("new.rs"), "").expect("written");
    git(&authz, &["add", "new.rs"]);
    is_told(&mut index).await;

    let files = index.files().await.expect("read");
    assert_eq!(files.paths, ["new.rs"]);
}

#[tokio::test]
async fn an_index_that_is_broken_or_missing_is_not_one_without_files() {
    let machine = Machine::new();
    let main = machine.at("main");
    fs::write(main.join("kept.rs"), "").expect("written");
    git(&main, &["add", "kept.rs"]);
    let main = moved(&main, machine.at("moved"));
    let index_file = main.join(".git/index");
    let whole = fs::read(&index_file).expect("read");
    let mut index = GitCheckouts.index(&main).await.expect("opened");

    // Where it was cut off decides whether git notices, or lists a name that no file has, or even the right one.
    let mut broken = Vec::new();
    for end in [whole.len() / 4, whole.len() / 2, whole.len() - 1] {
        fs::write(&index_file, &whole[..end]).expect("written");
        broken.push(index.files().await);
    }
    fs::remove_file(&index_file).expect("removed");
    let missing = index.files().await;
    is_told(&mut index).await;
    drop(index);
    let main = moved(&main, machine.at("moved-again"));
    let mut index = GitCheckouts.index(&main).await.expect("opened");
    let still_missing = index.files().await;
    let back = main.join(".git/index.lock");
    fs::write(&back, &whole).expect("written");
    fs::rename(&back, main.join(".git/index")).expect("renamed");
    is_told(&mut index).await;

    assert!(broken.iter().all(Result::is_err), "{broken:?}");
    assert!(missing.is_err(), "{missing:?}");
    assert!(still_missing.is_err(), "{still_missing:?}");
    assert_eq!(index.files().await.expect("read").paths, ["kept.rs"]);
}

#[tokio::test]
async fn an_index_that_git_writes_without_a_checksum_is_whole_until_it_is_cut_off() {
    let machine = Machine::new();
    for setting in ["index.skipHash", "feature.manyFiles"] {
        let clone = machine.at(setting);
        git(&machine.project, &["init", "--quiet", setting]);
        git(&clone, &["config", setting, "true"]);
        fs::write(clone.join("kept.rs"), "").expect("written");
        git(&clone, &["add", "kept.rs"]);
        let index_file = clone.join(".git/index");
        let whole = fs::read(&index_file).expect("read");
        assert!(whole.ends_with(&[0; 20]), "{setting} leaves it out");

        let mut index = GitCheckouts.index(&clone).await.expect("opened");
        let files = index.files().await.expect("read");
        fs::write(&index_file, &whole[..whole.len() / 2]).expect("written");
        let broken = index.files().await;

        assert_eq!(files.paths, ["kept.rs"], "{setting}");
        assert!(broken.is_err(), "{setting}: {broken:?}");
    }
}

#[tokio::test]
async fn the_files_of_a_repository_with_another_hash_are_listed() {
    let machine = Machine::new();
    let init = ["init", "--quiet", "--object-format=sha256", "sha256"];
    git(&machine.project, &init);
    let clone = machine.at("sha256");
    fs::write(clone.join("kept.rs"), "").expect("written");
    git(&clone, &["add", "kept.rs"]);

    let mut index = GitCheckouts.index(&clone).await.expect("opened");
    let files = index.files().await.expect("read");

    assert_eq!(files.paths, ["kept.rs"]);
}

#[tokio::test]
async fn a_split_or_a_sparse_index_and_a_name_that_is_no_text_leave_the_other_files_listed() {
    let machine = Machine::new();
    let main = machine.at("main");
    for directory in ["docs", "src"] {
        fs::create_dir_all(main.join(directory)).expect("a directory");
        fs::write(main.join(directory).join("one"), "one").expect("written");
    }
    git(&main, &["add", "docs", "src"]);
    git(&main, &["commit", "--quiet", "-m", "two files"]);
    let mut index = GitCheckouts.index(&main).await.expect("opened");

    git(
        &main,
        &["sparse-checkout", "set", "--cone", "--sparse-index", "src"],
    );
    assert!(!main.join("docs").exists());
    let sparse = index.files().await.expect("read");
    git(&main, &["sparse-checkout", "disable"]);
    git(&main, &["update-index", "--split-index"]);
    let split = index.files().await.expect("read");
    // Not every disk takes such a name, and git's index does.
    let blob = git(&main, &["hash-object", "src/one"]);
    let entry = [format!("100644,{blob},src/").as_bytes(), b"\xff.rs"].concat();
    let added = Command::new("git")
        .arg("-C")
        .arg(&main)
        .args(["update-index", "--add", "--cacheinfo"])
        .arg(OsStr::from_bytes(&entry))
        .status();
    assert!(added.expect("git runs").success());
    let no_text = index.files().await.expect("read");

    let both = ["docs/one", "src/one"];
    assert_eq!(sparse.paths, both, "git tracks what is not checked out");
    assert_eq!(split.paths, both);
    assert_eq!(no_text.paths, both);
    assert_eq!(no_text.left_out, 1);
}

/// Commits the files `names` in the checkout at `directory`, each with a text of its own.
fn commit_files(directory: &Path, names: &[&str]) {
    for name in names {
        let file = directory.join(name);
        fs::create_dir_all(file.parent().expect("a directory")).expect("a directory");
        fs::write(file, format!("{name}\n")).expect("written");
    }
    git(directory, &["add", "."]);
    commit(directory, "files");
}

#[tokio::test]
async fn a_change_that_git_was_told_not_to_look_at_is_work() {
    for mark in ["--skip-worktree", "--assume-unchanged"] {
        let machine = Machine::new();
        commit_files(&machine.origin, &["settings", "as-it-was", "gone"]);
        git(&machine.at("main"), &["pull", "--quiet"]);
        let path = machine.make("login", "fix/login").await;
        for name in ["settings", "as-it-was", "gone"] {
            git(&path, &["update-index", mark, name]);
        }
        fs::write(path.join("settings"), "mine\n").expect("written");
        // The same text with another time is no change.
        fs::write(path.join("as-it-was"), "as-it-was\n").expect("written");
        fs::remove_file(path.join("gone")).expect("removed");
        assert_eq!(git(&path, &["status", "--porcelain"]), "", "{mark}");
        let marks = git(&path, &["ls-files", "-v"]);

        let read = GitCheckouts
            .work_in(&path, &machine.project, &BTreeMap::new())
            .await;
        let refused = GitCheckouts
            .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
            .await;

        assert_eq!(read.expect("read").work.uncommitted, 1, "{mark}");
        let lost = Err(RemoveWorktreeError::WorkWouldBeLost {
            path: path.clone(),
            work: work(1, 0),
        });
        assert_eq!(refused, lost, "{mark}");
        let settings = fs::read_to_string(path.join("settings"));
        assert_eq!(settings.expect("read"), "mine\n", "{mark}");
        assert_eq!(git(&path, &["ls-files", "-v"]), marks, "{mark}");
    }
}

#[tokio::test]
async fn a_change_that_git_was_told_not_to_look_at_is_work_in_a_nested_worktree_and_a_submodule() {
    let machine = machine_with_a_submodule();
    let path = machine.make("login", "fix/login").await;
    git(&path, &[&FROM_DISK[..], &["update", "--init"]].concat());
    let submodule = path.join("lib");
    for checkout in [&submodule, &path] {
        commit_files(checkout, &["settings"]);
    }
    let nested = path.join("nested");
    git(
        &path,
        &["worktree", "add", "--quiet", "-b", "nested", "nested"],
    );
    for checkout in [&submodule, &nested] {
        git(checkout, &["update-index", "--skip-worktree", "settings"]);
        fs::write(checkout.join("settings"), "mine\n").expect("written");
        assert_eq!(git(checkout, &["status", "--porcelain"]), "");
    }

    let read = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await;

    let read = read.expect("read");
    assert_eq!(
        read.work.uncommitted, 2,
        "git names a repository as one file"
    );
    let mut of_nested = read.nested.into_iter().map(|it| (it.path, it.work));
    let has = |(path, work): (PathBuf, Result<WorkToLose, NestedNotKnown>)| {
        (path, work.map(|work| work.uncommitted))
    };
    assert_eq!(of_nested.next().map(has), Some((nested, Ok(1))));
}

#[tokio::test]
async fn what_a_sparse_checkout_leaves_out_is_no_work() {
    let machine = Machine::new();
    commit_files(&machine.origin, &["kept/one", "left-out/two"]);
    git(&machine.at("main"), &["pull", "--quiet"]);
    let path = machine.make("login", "fix/login").await;
    git(&path, &["sparse-checkout", "set", "kept"]);
    assert!(!path.join("left-out").exists());

    let read = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await;
    let removed = GitCheckouts
        .remove(&to_remove(&path, IfWorkIsLost::Refuse), &machine.project)
        .await;

    assert_eq!(read.expect("read").work, WorkToLose::default());
    assert_eq!(removed, Ok(()));
    assert!(!path.exists());
}

#[tokio::test]
async fn every_stash_of_a_clone_is_work_and_not_the_newest_alone() {
    let machine = Machine::new();
    commit_files(&machine.origin, &["notes"]);
    let main = machine.at("main");
    git(&main, &["pull", "--quiet"]);
    let mut counted = Vec::new();
    for text in ["one", "two", "three"] {
        fs::write(main.join("notes"), text).expect("written");
        git(&main, &["stash", "--quiet"]);

        let read = read_clone(&machine).await.expect("read");

        counted.push(read.work.unpushed);
    }

    // Two may share the commit of what was staged, when that was the same in the same second.
    assert!(
        counted.is_sorted_by(|before, after| before < after),
        "{counted:?}"
    );
}

/// A worktree with the submodule `lib`, which is checked out as it is committed, with a file `settings` in it.
async fn with_a_checked_out_submodule(machine: &Machine) -> (PathBuf, PathBuf) {
    let path = machine.make("login", "fix/login").await;
    git(&path, &[&FROM_DISK[..], &["update", "--init"]].concat());
    let lib = path.join("lib");
    commit_files(&lib, &["settings"]);
    git(&path, &["add", "lib"]);
    commit(&path, "the library");
    (path, lib)
}

/// How many files are not committed in the worktree at `path`, of which `git status` says nothing.
async fn uncommitted_unseen_by_git(machine: &Machine, path: &Path) -> usize {
    assert_eq!(git(path, &["status", "--porcelain"]), "");
    let read = GitCheckouts
        .work_in(path, &machine.project, &BTreeMap::new())
        .await;
    read.expect("read").work.uncommitted
}

#[tokio::test]
async fn a_change_in_a_submodule_that_git_was_told_not_to_look_at_is_work() {
    for mark in ["--skip-worktree", "--assume-unchanged"] {
        for file in ["settings", "new"] {
            let machine = machine_with_a_submodule();
            let (path, lib) = with_a_checked_out_submodule(&machine).await;
            git(&path, &["update-index", mark, "lib"]);
            assert_eq!(uncommitted_unseen_by_git(&machine, &path).await, 0);

            fs::write(lib.join(file), "mine\n").expect("written");

            let counted = uncommitted_unseen_by_git(&machine, &path).await;
            assert_eq!(counted, 1, "{mark} {file}");
        }
    }
}

#[tokio::test]
async fn a_new_file_in_a_submodule_is_work_also_when_git_is_told_not_to_show_it() {
    let machine = machine_with_a_submodule();
    let (path, lib) = with_a_checked_out_submodule(&machine).await;
    git(&lib, &["config", "status.showUntrackedFiles", "no"]);
    fs::write(lib.join("new"), "mine\n").expect("written");

    assert_eq!(uncommitted_unseen_by_git(&machine, &path).await, 1);
}

#[tokio::test]
async fn what_a_rebase_put_aside_in_a_submodule_is_work() {
    let machine = machine_with_a_submodule();
    let (path, lib) = with_a_checked_out_submodule(&machine).await;
    git(&lib, &["config", "user.name", "test"]);
    git(&lib, &["config", "user.email", "test@example.com"]);
    fs::write(lib.join("settings"), "mine\n").expect("written");
    stop_a_rebase(&lib, &["--autostash"]);
    git(&path, &["add", "lib"]);
    git(
        &path,
        &[
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "where it stopped",
        ],
    );

    assert_eq!(uncommitted_unseen_by_git(&machine, &path).await, 1);
}

#[tokio::test]
async fn a_change_that_shows_in_no_size_and_no_time_is_work_next_to_a_marked_file_and_in_it() {
    let machine = Machine::new();
    commit_files(&machine.origin, &["marked", "other"]);
    git(&machine.at("main"), &["pull", "--quiet"]);
    let path = machine.make("login", "fix/login").await;
    // The time of the last change alone says when a file is from, which a test can set.
    git(&path, &["config", "core.trustctime", "false"]);
    let of_git = PathBuf::from(git(&path, &["rev-parse", "--absolute-git-dir"]));
    let an_hour_ago = SystemTime::now() - Duration::from_secs(60 * 60);
    let make_old = |files: &[&Path]| {
        for file in files {
            let file = fs::File::options().write(true).open(file).expect("open");
            file.set_modified(an_hour_ago).expect("set");
        }
    };
    let (marked, other) = (path.join("marked"), path.join("other"));
    make_old(&[&marked, &other]);
    git(&path, &["update-index", "--refresh"]);
    git(&path, &["update-index", "--skip-worktree", "marked"]);

    // Both changed right after the index was written.
    fs::write(&marked, "MARKED\n").expect("written");
    fs::write(&other, "OTHER\n").expect("written");
    make_old(&[&marked, &other, &of_git.join("index")]);

    let read = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await;
    assert_eq!(read.expect("read").work.uncommitted, 2);

    // Git writes its index anew, and what it kept of the marked file is older than that then.
    git(&path, &["add", "other"]);
    let read = GitCheckouts
        .work_in(&path, &machine.project, &BTreeMap::new())
        .await;
    assert_eq!(read.expect("read").work.uncommitted, 2);
}

#[tokio::test]
async fn a_change_is_work_also_when_git_marks_every_file_that_it_writes() {
    let machine = Machine::new();
    commit_files(&machine.origin, &["one", "two"]);
    git(&machine.at("main"), &["pull", "--quiet"]);
    git(&machine.at("main"), &["config", "core.ignoreStat", "true"]);
    let path = machine.make("login", "fix/login").await;
    assert_eq!(uncommitted_unseen_by_git(&machine, &path).await, 0);

    for name in ["one", "two"] {
        fs::write(path.join(name), "mine\n").expect("written");
    }

    assert_eq!(uncommitted_unseen_by_git(&machine, &path).await, 2);
}
