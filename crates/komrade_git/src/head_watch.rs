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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadsChange {
    /// A branch is at another commit, or a worktree has another branch checked out.
    Heads,
    /// A worktree came or went, and a head may have moved too. It is also what is told when the system lost count of
    /// what changed: anything may have.
    Worktrees,
}

/// Why the system watches nothing.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("the branches of the clones cannot be watched: {reason}")]
pub struct HeadWatchError {
    pub reason: String,
}

/// How often each was seen to change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Seen {
    heads: u64,
    worktrees: u64,
}

/// A watch over the heads of some clones, until it is dropped.
#[derive(Debug)]
pub struct HeadWatch {
    watcher: RecommendedWatcher,
    watched: BTreeMap<PathBuf, RecursiveMode>,
    seen: watch::Receiver<Seen>,
    /// What [`changed`](Self::changed) told so far.
    told: Seen,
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
        let (sees, seen) = watch::channel(Seen::default());
        let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            let change = match event {
                Ok(event) => {
                    if event.need_rescan() {
                        tracing::warn!("the system lost changes of the clones, which are read again");
                    }
                    change_in(&event)
                }
                Err(error) => {
                    tracing::warn!(%error, "a change of a branch may have been missed, and the clones are read again");
                    Some(HeadsChange::Worktrees)
                }
            };
            if let Some(change) = change {
                sees.send_modify(|seen| match change {
                    HeadsChange::Heads => seen.heads += 1,
                    HeadsChange::Worktrees => seen.worktrees += 1,
                });
            }
        })
        .map_err(|error| HeadWatchError {
            reason: error.to_string(),
        })?;
        Ok(Self {
            watcher,
            watched: BTreeMap::new(),
            seen,
            told: Seen::default(),
            looked_at: 0,
        })
    }

    /// Watches the clones with these git directories from now on, and no other. What is read of them after this is what
    /// [`changed`](Self::changed) tells of when it is another one.
    ///
    /// It looks at the disk. A directory that cannot be watched is logged, and the others are.
    pub fn follow(&mut self, clones: &BTreeSet<PathBuf>) {
        let worktrees = self.seen.borrow().worktrees;
        // The system lets go of a directory that went, also when another came in its place.
        let again = self.looked_at != worktrees;
        self.looked_at = worktrees;
        let wanted: BTreeMap<PathBuf, RecursiveMode> = clones
            .iter()
            .flat_map(|clone| directories_of(clone))
            .collect();
        let left = self.watched.keys().filter(|it| !wanted.contains_key(*it));
        let joined = wanted
            .iter()
            .filter(|(path, _)| again || !self.watched.contains_key(*path));
        let mut changes: Vec<PathOp> = left.map(PathOp::unwatch).collect();
        changes.extend(
            joined.map(|(path, mode)| PathOp::Watch(path.clone(), WatchPathConfig::new(*mode))),
        );
        self.watched = wanted;
        while !changes.is_empty() {
            let Err(error) = self.watcher.update_paths(changes) else {
                return;
            };
            // One that is no longer watched went by itself.
            if !matches!(error.origin, Some(PathOp::Unwatch(_))) {
                tracing::warn!(error = %error.source, "the branches of a clone are not watched");
            }
            changes = error.remaining;
        }
    }

    /// Waits until something changed that was not told yet, and what changed with it has settled.
    ///
    /// When it is dropped before it returns, what it saw is told the next time.
    pub async fn changed(&mut self) -> HeadsChange {
        let told = self.told;
        let gone = self.seen.wait_for(|seen| *seen != told).await.is_err();
        if gone {
            return std::future::pending().await;
        }
        let seen = &self.seen;
        let settled = async {
            loop {
                let before = *seen.borrow();
                tokio::time::sleep(SETTLED_AFTER).await;
                if *seen.borrow() == before {
                    return;
                }
            }
        };
        // What still goes on after that is told the next time.
        let _ = tokio::time::timeout(TOLD_WITHIN, settled).await;
        self.told = *self.seen.borrow();
        if self.told.worktrees == told.worktrees {
            HeadsChange::Heads
        } else {
            HeadsChange::Worktrees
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

/// What `event` says of the heads, when it says something of them.
fn change_in(event: &Event) -> Option<HeadsChange> {
    if event.need_rescan() {
        return Some(HeadsChange::Worktrees);
    }
    let changes = event
        .paths
        .iter()
        .filter_map(|path| change_at(event.kind, path));
    changes.max_by_key(|change| *change == HeadsChange::Worktrees)
}

/// What it says of the heads that `path`, in the git directory of a clone, changed.
fn change_at(kind: EventKind, path: &Path) -> Option<HeadsChange> {
    let name = path.file_name()?.to_str()?;
    // git writes a file next to the one it replaces, which says nothing until it has its name.
    if matches!(kind, EventKind::Access(_)) || name.ends_with(".lock") {
        return None;
    }
    let above = path.parent().and_then(Path::file_name);
    let is_log = above.is_some_and(|above| above == "logs");
    if is_branch(path) || (matches!(name, "HEAD" | "packed-refs") && !is_log) {
        return Some(HeadsChange::Heads);
    }
    let is_of_worktrees = name == "worktrees" || above.is_some_and(|above| above == "worktrees");
    let came_or_went = !matches!(
        kind,
        EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Metadata(_))
    );
    (is_of_worktrees && came_or_went).then_some(HeadsChange::Worktrees)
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

    fn change(kind: EventKind, path: &str) -> Option<HeadsChange> {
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
            assert_eq!(change(WRITTEN, path), Some(HeadsChange::Heads), "{path}");
        }
    }

    #[test]
    fn a_worktree_that_comes_or_goes_is_a_change_of_the_worktrees() {
        let removed = EventKind::Remove(RemoveKind::Any);

        assert_eq!(
            change(CREATED, "worktrees"),
            Some(HeadsChange::Worktrees),
            "the first one of a clone"
        );
        assert_eq!(
            change(CREATED, "worktrees/one"),
            Some(HeadsChange::Worktrees)
        );
        assert_eq!(
            change(removed, "worktrees/one"),
            Some(HeadsChange::Worktrees)
        );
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
    fn when_the_system_lost_count_anything_may_have_changed() {
        let lost = Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan);

        assert_eq!(change_in(&lost), Some(HeadsChange::Worktrees));
    }

    #[test]
    fn a_clone_is_watched_at_three_places_however_many_worktrees_it_has() {
        let clone = tempfile::tempdir().unwrap();
        for directory in ["refs/heads", "worktrees/one", "worktrees/two", "objects"] {
            std::fs::create_dir_all(clone.path().join(directory)).unwrap();
        }

        assert_eq!(directories_of(clone.path()).len(), 3);
    }

    /// A watch over nothing, with what the system would tell it.
    fn told_by_hand() -> (HeadWatch, watch::Sender<Seen>) {
        let (sees, seen) = watch::channel(Seen::default());
        let watch = HeadWatch {
            seen,
            ..HeadWatch::new().unwrap()
        };
        (watch, sees)
    }

    #[tokio::test(start_paused = true)]
    async fn a_burst_is_one_change_and_one_that_does_not_end_is_told_all_the_same() {
        let (mut watch, sees) = told_by_hand();
        let moves = |times: u32| {
            let sees = sees.clone();
            async move {
                for _ in 0..times {
                    sees.send_modify(|seen| seen.heads += 1);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        };

        let (change, ()) = tokio::join!(watch.changed(), moves(20));
        assert_eq!(change, HeadsChange::Heads);
        let again = tokio::time::timeout(Duration::from_secs(60), watch.changed()).await;
        assert!(again.is_err(), "all of it was one change");

        let began = tokio::time::Instant::now();
        let endless = tokio::spawn(moves(1000));
        watch.changed().await;
        assert!(began.elapsed() < Duration::from_secs(6));
        endless.abort();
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
