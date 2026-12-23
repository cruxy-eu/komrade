//! Hears when a branch moves, in the clones it is told to watch.
//!
//! It watches the files that git writes then, in the git directory of each clone: its local branches, loose and packed,
//! and the `HEAD` of the clone and of each of its worktrees. It watches no working tree and nothing that a fetch
//! writes, and it has no timer: the system says when a file changed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use notify::event::ModifyKind;
use notify::{
    Event, EventKind, PathOp, RecommendedWatcher, RecursiveMode, WatchPathConfig, Watcher,
};
use thiserror::Error;
use tokio::sync::watch;

/// How long nothing changes before what changed is told: a rebase, or a fetch that moves many branches, is one change.
const SETTLED_AFTER: Duration = Duration::from_millis(500);

/// How long a change is held back at most while others go on, so a long rebase shows as it goes.
const TOLD_WITHIN: Duration = Duration::from_secs(5);

/// What changed in the clones that are watched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadsChange {
    /// In the clones with these git directories a branch is at another commit, or a worktree has another branch checked
    /// out. Nothing changed in any other.
    Heads(BTreeSet<PathBuf>),
    /// A worktree came or went, and a head may have moved too, in whichever clone. It is also what is told when the
    /// system lost count of what changed: anything may have.
    Worktrees,
}

/// Why the system watches nothing.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("the branches of the clones cannot be watched: {reason}")]
pub struct HeadWatchError {
    pub reason: String,
}

/// What a path that changed says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    Head,
    Worktrees,
}

/// What the system said so far.
#[derive(Debug, Default)]
struct Seen {
    /// How many changes there were.
    changes: u64,
    /// How many of them were of the worktrees.
    worktrees: u64,
    /// Where a head changed, as far as that was not told.
    heads: BTreeSet<PathBuf>,
}

impl Seen {
    fn takes(&mut self, event: &Event) {
        let changes = changes_in(event);
        if changes.is_empty() {
            return;
        }
        self.changes += 1;
        if changes
            .iter()
            .any(|(_, change)| *change == Change::Worktrees)
        {
            self.worktrees += 1;
        }
        let heads = changes.into_iter().map(|(path, _)| path.to_path_buf());
        self.heads.extend(heads);
    }

    /// Anything may have changed.
    fn takes_anything(&mut self) {
        self.changes += 1;
        self.worktrees += 1;
    }
}

/// A watch over the heads of some clones, until it is dropped.
#[derive(Debug)]
pub struct HeadWatch {
    watcher: RecommendedWatcher,
    watched: Watched,
    /// The git directories of the clones that it was told to watch.
    clones: BTreeSet<PathBuf>,
    seen: watch::Sender<Seen>,
    /// How many changes [`changed`](Self::changed) told so far, and how many of them were of the worktrees.
    told: (u64, u64),
    /// The worktrees that had come and gone when the directories were last looked at.
    looked_at: u64,
}

impl HeadWatch {
    /// A watch over no clone yet.
    ///
    /// # Errors
    ///
    /// [`HeadWatchError`] when the system gives no watch.
    pub fn new() -> Result<Self, HeadWatchError> {
        let seen = watch::Sender::new(Seen::default());
        let sees = seen.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| match event {
            Ok(event) if event.need_rescan() => {
                tracing::warn!("the system lost changes of the clones, which are read again");
                sees.send_modify(Seen::takes_anything);
            }
            Ok(event) => sees.send_modify(|seen| seen.takes(&event)),
            Err(error) => {
                tracing::warn!(%error, "a change of a branch may have been missed, and the clones are read again");
                sees.send_modify(Seen::takes_anything);
            }
        })
        .map_err(|error| HeadWatchError {
            reason: error.to_string(),
        })?;
        Ok(Self {
            watcher,
            watched: Watched::default(),
            clones: BTreeSet::new(),
            seen,
            told: (0, 0),
            looked_at: 0,
        })
    }

    /// Watches the clones with these git directories from now on, and no other. What is read of them after this is what
    /// [`changed`](Self::changed) tells of when it is another one.
    ///
    /// It looks at the disk. A directory that cannot be watched is logged, and the others are. It is tried again the
    /// next time.
    pub fn follow(&mut self, clones: &BTreeSet<PathBuf>) {
        let worktrees = self.seen.borrow().worktrees;
        if self.looked_at != worktrees {
            self.watched.may_be_gone();
        }
        self.looked_at = worktrees;
        self.clones.clone_from(clones);
        let wanted = clones
            .iter()
            .flat_map(|clone| directories_of(clone))
            .collect();
        self.watched.become_these(&mut self.watcher, wanted);
    }

    /// Waits until something changed that was not told yet, and what changed with it has settled.
    ///
    /// When it is dropped before it returns, what it saw is told the next time.
    pub async fn changed(&mut self) -> HeadsChange {
        let (changes, worktrees) = self.told;
        let mut seen = self.seen.subscribe();
        // This holds a sender, so the channel is open.
        let _ = seen.wait_for(|seen| seen.changes != changes).await;
        let settled = async {
            loop {
                let before = seen.borrow().changes;
                tokio::time::sleep(SETTLED_AFTER).await;
                if seen.borrow().changes == before {
                    return;
                }
            }
        };
        // What still goes on after that is told the next time.
        let _ = tokio::time::timeout(TOLD_WITHIN, settled).await;
        let mut heads = BTreeSet::new();
        self.seen.send_modify(|seen| {
            heads = std::mem::take(&mut seen.heads);
            self.told = (seen.changes, seen.worktrees);
        });
        if self.told.1 != worktrees {
            return HeadsChange::Worktrees;
        }
        let clones: Option<BTreeSet<PathBuf>> =
            heads.iter().map(|path| self.clone_around(path)).collect();
        // One in no clone that is known may be of any, by another name.
        clones.map_or(HeadsChange::Worktrees, HeadsChange::Heads)
    }

    /// The clone that `path` is in the git directory of. One may be in that of another, as a submodule is.
    fn clone_around(&self, path: &Path) -> Option<PathBuf> {
        let mut around = path.ancestors();
        around.find_map(|it| self.clones.get(it)).cloned()
    }
}

/// The directories that the system watches.
#[derive(Debug, Default)]
struct Watched {
    directories: BTreeMap<PathBuf, RecursiveMode>,
    /// Those that it may have let go of by itself, which are watched anew.
    lost: BTreeSet<PathBuf>,
    /// Those that it would not watch the last time, each of which was logged.
    refused: BTreeSet<PathBuf>,
}

impl Watched {
    /// The system lets go of a directory that went, also when another came in its place.
    fn may_be_gone(&mut self) {
        self.lost = self.directories.keys().cloned().collect();
    }

    /// Has `watcher` watch `wanted`, and no other directory. What it refuses is not among the watched ones, so it is
    /// tried again the next time.
    fn become_these(
        &mut self,
        watcher: &mut impl Watcher,
        wanted: BTreeMap<PathBuf, RecursiveMode>,
    ) {
        let left = self
            .directories
            .keys()
            .filter(|it| !wanted.contains_key(*it));
        let lost = std::mem::take(&mut self.lost);
        let joined = wanted
            .iter()
            .filter(|(path, _)| lost.contains(*path) || !self.directories.contains_key(*path));
        let mut changes: Vec<PathOp> = left.map(PathOp::unwatch).collect();
        changes.extend(
            joined.map(|(path, mode)| PathOp::Watch(path.clone(), WatchPathConfig::new(*mode))),
        );
        self.directories = wanted;
        let before = std::mem::take(&mut self.refused);
        while !changes.is_empty() {
            let Err(error) = watcher.update_paths(changes) else {
                return;
            };
            changes = error.remaining;
            match error.origin {
                Some(PathOp::Watch(path, _)) => {
                    if !before.contains(&path) {
                        tracing::warn!(path = %path.display(), error = %error.source, "a clone is not watched");
                    }
                    self.directories.remove(&path);
                    self.refused.insert(path);
                }
                // One that is no longer watched went by itself.
                Some(_) => {}
                None => {
                    tracing::warn!(error = %error.source, "the clones are not watched");
                    self.may_be_gone();
                }
            }
        }
    }
}

/// The directories in which git writes when a head of the clone with the git directory `clone` moves: the same three
/// however many worktrees it has. The rest of it, where a fetch writes most, is not among them.
fn directories_of(clone: &Path) -> Vec<(PathBuf, RecursiveMode)> {
    let mut directories = vec![
        (clone.to_path_buf(), RecursiveMode::NonRecursive),
        (clone.join("refs/heads"), RecursiveMode::Recursive),
        (clone.join("worktrees"), RecursiveMode::Recursive),
    ];
    directories.retain(|(directory, _)| directory.is_dir());
    directories
}

/// The paths of `event` that say something of the heads, with what they say.
fn changes_in(event: &Event) -> Vec<(&Path, Change)> {
    let paths = event.paths.iter();
    paths
        .filter_map(|path| Some((path.as_path(), change_at(event.kind, path)?)))
        .collect()
}

/// What it says of the heads that `path`, in the git directory of a clone, changed.
fn change_at(kind: EventKind, path: &Path) -> Option<Change> {
    let name = path.file_name()?.to_str()?;
    // git writes a file next to the one it replaces, which says nothing until it has its name.
    if matches!(kind, EventKind::Access(_)) || name.ends_with(".lock") {
        return None;
    }
    let above = path.parent().and_then(Path::file_name);
    let is_log = above.is_some_and(|above| above == "logs");
    if is_branch(path) || (matches!(name, "HEAD" | "packed-refs") && !is_log) {
        return Some(Change::Head);
    }
    let is_of_worktrees = name == "worktrees" || above.is_some_and(|above| above == "worktrees");
    let came_or_went = !matches!(
        kind,
        EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Metadata(_))
    );
    (is_of_worktrees && came_or_went).then_some(Change::Worktrees)
}

/// Whether `path` is a local branch, or a directory of some.
fn is_branch(path: &Path) -> bool {
    let parts: Vec<Component<'_>> = path.components().collect();
    parts
        .windows(2)
        .any(|parts| parts[0].as_os_str() == "refs" && parts[1].as_os_str() == "heads")
}

#[cfg(test)]
mod tests {
    use notify::event::{AccessKind, CreateKind, DataChange, RemoveKind};

    use super::*;
    use crate::command::run_git_at;

    const CREATED: EventKind = EventKind::Create(CreateKind::Any);
    const WRITTEN: EventKind = EventKind::Modify(ModifyKind::Data(DataChange::Any));

    fn change(kind: EventKind, path: &str) -> Option<Change> {
        change_at(kind, &Path::new("/work/widgets/.git").join(path))
    }

    #[test]
    fn a_branch_that_is_written_and_a_head_that_names_another_are_changes_of_the_heads() {
        for path in [
            "refs/heads/main",
            "refs/heads/feature/worktrees/one",
            "packed-refs",
            "HEAD",
            "worktrees/one/HEAD",
        ] {
            assert_eq!(change(WRITTEN, path), Some(Change::Head), "{path}");
        }
    }

    #[test]
    fn a_worktree_that_comes_or_goes_is_a_change_of_the_worktrees() {
        let removed = EventKind::Remove(RemoveKind::Any);

        assert_eq!(
            change(CREATED, "worktrees"),
            Some(Change::Worktrees),
            "the first one of a clone"
        );
        assert_eq!(change(CREATED, "worktrees/one"), Some(Change::Worktrees));
        assert_eq!(change(removed, "worktrees/one"), Some(Change::Worktrees));
        assert_eq!(change(WRITTEN, "worktrees/one"), None);
    }

    #[test]
    fn what_git_writes_for_a_status_or_a_fetch_is_no_change() {
        for path in [
            "index",
            "FETCH_HEAD",
            "ORIG_HEAD",
            "refs/heads/main.lock",
            "HEAD.lock",
            "worktrees/one/index",
            "worktrees/one/logs/HEAD",
            "worktrees/one/locked",
        ] {
            assert_eq!(change(CREATED, path), None, "{path}");
        }
        assert_eq!(
            change(EventKind::Access(AccessKind::Any), "HEAD"),
            None,
            "somebody read it"
        );
    }

    #[test]
    fn a_clone_is_watched_at_three_places_however_many_worktrees_it_has() {
        let clone = tempfile::tempdir().unwrap();
        for directory in ["refs/heads", "worktrees/one", "worktrees/two", "objects"] {
            std::fs::create_dir_all(clone.path().join(directory)).unwrap();
        }

        assert_eq!(directories_of(clone.path()).len(), 3);
    }

    /// The system says that `path` was written.
    fn written(watch: &watch::Sender<Seen>, path: &str) {
        let event = Event::new(WRITTEN).add_path(path.into());
        watch.send_modify(|seen| seen.takes(&event));
    }

    #[tokio::test(start_paused = true)]
    async fn a_burst_is_one_change_and_one_that_does_not_end_is_told_all_the_same() {
        let mut watch = HeadWatch::new().unwrap();
        watch.clones = ["/git/widgets".into()].into();
        let sees = watch.seen.clone();
        let moves = |times: u32| {
            let sees = sees.clone();
            async move {
                for _ in 0..times {
                    written(&sees, "/git/widgets/refs/heads/main");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        };

        let (change, ()) = tokio::join!(watch.changed(), moves(20));
        assert_eq!(change, HeadsChange::Heads(["/git/widgets".into()].into()));
        let again = tokio::time::timeout(Duration::from_secs(60), watch.changed()).await;
        assert!(again.is_err(), "all of it was one change");

        let began = tokio::time::Instant::now();
        let endless = tokio::spawn(moves(1000));
        watch.changed().await;
        assert!(began.elapsed() < Duration::from_secs(6));
        endless.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_change_says_in_which_clones_and_when_that_is_not_known_anything_may_have_changed() {
        let mut watch = HeadWatch::new().unwrap();
        watch.clones = ["/git/one", "/git/two", "/git/two/modules/in", "/git/three"]
            .map(PathBuf::from)
            .into();
        let sees = watch.seen.clone();

        written(&sees, "/git/one/worktrees/login/HEAD");
        written(&sees, "/git/two/modules/in/packed-refs");
        let in_two = ["/git/one", "/git/two/modules/in"].map(PathBuf::from);
        assert_eq!(watch.changed().await, HeadsChange::Heads(in_two.into()));

        written(&sees, "/git/three/index");
        written(&sees, "/git/three/HEAD");
        let in_one = ["/git/three".into()];
        assert_eq!(watch.changed().await, HeadsChange::Heads(in_one.into()));

        written(&sees, "/private/git/one/HEAD");
        assert_eq!(watch.changed().await, HeadsChange::Worktrees);

        sees.send_modify(Seen::takes_anything);
        assert_eq!(watch.changed().await, HeadsChange::Worktrees);
    }

    /// A system that watches no more than so many directories.
    struct Room {
        directories: usize,
        watched: BTreeSet<PathBuf>,
    }

    impl Watcher for Room {
        fn new<F: notify::EventHandler>(_: F, _: notify::Config) -> notify::Result<Self> {
            Ok(Self {
                directories: 0,
                watched: BTreeSet::new(),
            })
        }

        fn watch(&mut self, path: &Path, _: RecursiveMode) -> notify::Result<()> {
            if self.watched.len() == self.directories {
                return Err(notify::Error::new(notify::ErrorKind::MaxFilesWatch));
            }
            self.watched.insert(path.into());
            Ok(())
        }

        fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
            self.watched.remove(path);
            Ok(())
        }

        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::NullWatcher
        }
    }

    #[test]
    fn a_directory_that_the_system_refuses_is_tried_again_the_next_time() {
        let names =
            |names: &[&str]| -> BTreeSet<PathBuf> { names.iter().map(PathBuf::from).collect() };
        let wanted = |all: &[&str]| {
            let all = names(all).into_iter();
            all.map(|path| (path, RecursiveMode::Recursive)).collect()
        };
        let mut system = Room {
            directories: 2,
            watched: BTreeSet::new(),
        };
        let mut watched = Watched::default();

        watched.become_these(&mut system, wanted(&["a", "b", "c", "d"]));
        assert_eq!(system.watched, names(&["a", "b"]));
        assert_eq!(watched.refused, names(&["c", "d"]));

        watched.become_these(&mut system, wanted(&["a", "c", "d"]));
        assert_eq!(system.watched, names(&["a", "c"]), "there is room for one");

        system.directories = 3;
        watched.become_these(&mut system, wanted(&["a", "c", "d"]));
        assert_eq!(system.watched, names(&["a", "c", "d"]));
        assert_eq!(watched.refused, names(&[]));
    }

    /// The next change, which comes long before the limit.
    async fn soon(watch: &mut HeadWatch) -> HeadsChange {
        let changed = tokio::time::timeout(Duration::from_secs(20), watch.changed());
        changed.await.expect("the system says that a file changed")
    }

    #[tokio::test]
    async fn a_commit_in_a_worktree_and_a_worktree_that_comes_are_told() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        let (main, linked) = (root.join("main"), root.join("linked"));
        std::fs::create_dir(&main).unwrap();
        let commit = ["commit", "--quiet", "--allow-empty", "-m", "one"];
        for args in [
            &["init", "--quiet"][..],
            &["config", "user.name", "Ada"],
            &["config", "user.email", "ada@example.com"],
            &commit,
            &["worktree", "add", "--quiet", "-b", "login", "../linked"],
        ] {
            run_git_at(&main, args).unwrap();
        }
        let mut watch = HeadWatch::new().unwrap();
        watch.follow(&[main.join(".git")].into());

        run_git_at(&linked, &commit).unwrap();
        // The system may tell of the worktree too, which was made a moment before the watch began.
        soon(&mut watch).await;
        run_git_at(
            &main,
            &["worktree", "add", "--quiet", "-b", "form", "../form"],
        )
        .unwrap();
        let mut change = soon(&mut watch).await;
        while change != HeadsChange::Worktrees {
            change = soon(&mut watch).await;
        }
        watch.follow(&[main.join(".git")].into());

        run_git_at(&root.join("form"), &commit).unwrap();
        soon(&mut watch).await;
    }
}
