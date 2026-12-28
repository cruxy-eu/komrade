//! Which worktrees have their files read, and what is known of those. Sans-IO.
//!
//! The index of a worktree is read and watched only while somebody follows its files, and nothing of them is kept
//! after that.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_control_api::{Revision, RunId, Snapshot};
use komrade_workspaces_api::{FileList, FileListChange};

use crate::sizes::Followed;

/// Names one reading of a worktree. What an earlier one still says is not heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ReadingId(u64);

/// What to do about the reading of a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// Read the files of the worktree at `path` now and each time they change, in place of an earlier reading of it.
    /// `before` is what is known of them, for the first thing it finds to be [compared](Found::compared) with.
    Read {
        path: PathBuf,
        reading: ReadingId,
        before: Arc<FileList>,
    },
    /// Nobody follows them any more, or it is gone.
    Stop { path: PathBuf },
}

/// What a reading found, with what that changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    list: Arc<FileList>,
    change: FileListChange,
}

impl Found {
    /// The files are `now`, after they were `before`. None when they are the same.
    ///
    /// It takes a step for each file, so whoever reads them does it, and not the task that every request waits for.
    pub(crate) fn compared(before: &FileList, now: &Arc<FileList>) -> Option<Self> {
        Some(Self {
            change: before.change_to(now)?,
            list: Arc::clone(now),
        })
    }
}

/// A change to publish: the worktree it is of, its revision, and what it is.
pub(crate) type Published = (PathBuf, Revision, FileListChange);

#[derive(Debug, Default)]
pub(crate) struct Files {
    /// Every worktree of the tree.
    worktrees: BTreeSet<PathBuf>,
    followed: BTreeMap<PathBuf, OfWorktree>,
    /// The last revision of each that was followed, which only goes up.
    revisions: BTreeMap<PathBuf, Revision>,
    last_reading: u64,
}

#[derive(Debug, Default)]
struct OfWorktree {
    /// None while its worktree is not there.
    reading: Option<ReadingId>,
    /// It is still being read when the tree never had the worktree.
    list: Arc<FileList>,
}

impl Files {
    /// Takes the worktrees that are in the tree now. One that is followed and went is said to be gone, and is read
    /// again when it is back.
    pub(crate) fn listed(&mut self, now: BTreeSet<PathBuf>) -> (Vec<Step>, Vec<Published>) {
        self.worktrees = now;
        let mut steps = Vec::new();
        let mut published = Vec::new();
        let paths: Vec<PathBuf> = self.followed.keys().cloned().collect();
        for path in paths {
            let is_read = self.followed[&path].reading.is_some();
            match (self.worktrees.contains(&path), is_read) {
                (true, false) => steps.extend(self.read(&path)),
                (false, true) => {
                    if let Some(followed) = self.followed.get_mut(&path) {
                        followed.reading = None;
                    }
                    let reason = "no worktree is there".to_owned();
                    published.extend(self.gone(&path, reason));
                    steps.push(Step::Stop { path });
                }
                (true, true) | (false, false) => {}
            }
        }
        (steps, published)
    }

    /// Takes whether anybody follows the files of the worktree at `path` now. One that the tree does not have is not
    /// read, and is once the tree has it.
    pub(crate) fn followed(&mut self, path: &Path, followed: Followed) -> Option<Step> {
        match followed {
            Followed::BySomebody => {
                if self.followed.contains_key(path) {
                    return None;
                }
                self.followed.insert(path.into(), OfWorktree::default());
                match self.worktrees.contains(path) {
                    true => self.read(path),
                    false => None,
                }
            }
            Followed::ByNobody => {
                self.followed.remove(path)?.reading?;
                Some(Step::Stop { path: path.into() })
            }
        }
    }

    /// Some time went by: all that somebody follows is read again, for a worktree that was replaced by another at its
    /// path, or could not be watched.
    pub(crate) fn read_again(&mut self) -> Vec<Step> {
        let read = self.followed.iter().filter(|(_, it)| it.reading.is_some());
        let paths: Vec<PathBuf> = read.map(|(path, _)| path.clone()).collect();
        paths.iter().filter_map(|path| self.read(path)).collect()
    }

    fn read(&mut self, path: &Path) -> Option<Step> {
        let followed = self.followed.get_mut(path)?;
        self.last_reading += 1;
        let reading = ReadingId(self.last_reading);
        followed.reading = Some(reading);
        Some(Step::Read {
            path: path.into(),
            reading,
            before: Arc::clone(&followed.list),
        })
    }

    /// Takes what `reading` found at `path`.
    pub(crate) fn found(
        &mut self,
        path: &Path,
        reading: ReadingId,
        found: Found,
    ) -> Option<Published> {
        if self.followed.get(path)?.reading != Some(reading) {
            return None;
        }
        self.take(path, found)
    }

    fn gone(&mut self, path: &Path, reason: String) -> Option<Published> {
        let now = Arc::new(FileList::Unavailable { reason });
        let found = Found::compared(&self.followed.get(path)?.list, &now)?;
        self.take(path, found)
    }

    fn take(&mut self, path: &Path, Found { list, change }: Found) -> Option<Published> {
        let followed = self.followed.get_mut(path)?;
        followed.list = list;
        let revision = self.revisions.entry(path.into()).or_default();
        *revision = revision.next();
        Some((path.into(), *revision, change))
    }

    /// The files of the worktree at `path` as they are known now. None when the tree has no such worktree, and had none
    /// while somebody followed it.
    pub(crate) fn snapshot(&self, path: &Path, run: RunId) -> Option<Snapshot<Arc<FileList>>> {
        let list = self.followed.get(path).map(|it| Arc::clone(&it.list));
        let list = list.unwrap_or_default();
        if *list == FileList::Reading && !self.worktrees.contains(path) {
            return None;
        }
        Some(Snapshot {
            run,
            revision: self.revisions.get(path).copied().unwrap_or_default(),
            state: list,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "/git/kp/main";

    fn worktrees() -> BTreeSet<PathBuf> {
        BTreeSet::from([MAIN.into()])
    }

    fn list(paths: &[&str]) -> FileList {
        FileList::Listed {
            paths: paths.iter().map(|path| (*path).to_owned()).collect(),
            left_out: 0,
        }
    }

    /// What a reading that found `before` last finds when the files are `now`.
    fn found(before: &[&str], now: &[&str]) -> Found {
        let now = Arc::new(list(now));
        Found::compared(&list(before), &now).expect("a change")
    }

    /// The same of a reading that found nothing yet.
    fn first_found(now: &[&str]) -> Found {
        Found::compared(&FileList::Reading, &Arc::new(list(now))).expect("a change")
    }

    /// The files of a worktree that somebody follows, and its first reading.
    fn followed() -> (Files, ReadingId) {
        let mut files = Files::default();
        files.listed(worktrees());
        let step = files.followed(Path::new(MAIN), Followed::BySomebody);
        let Some(Step::Read { reading, .. }) = step else {
            panic!("not read: {step:?}");
        };
        (files, reading)
    }

    #[test]
    fn a_worktree_is_read_while_somebody_follows_it_and_only_what_changed_is_published() {
        let main = Path::new(MAIN);
        let (mut files, reading) = followed();

        let first = files.found(main, reading, first_found(&["a", "b"]));
        let same = Found::compared(&list(&["a", "b"]), &Arc::new(list(&["a", "b"])));
        let second = files.found(main, reading, found(&["a", "b"], &["b", "c"]));

        assert!(matches!(first, Some((_, _, FileListChange::Stated { .. }))));
        assert_eq!(same, None);
        let (_, revision, change) = second.expect("a change");
        assert_eq!(
            change,
            FileListChange::Moved {
                added: vec!["c".into()],
                gone: vec!["a".into()],
                left_out: 0,
            }
        );
        let stop = files.followed(main, Followed::ByNobody);
        assert_eq!(stop, Some(Step::Stop { path: main.into() }));
        let late = found(&["b", "c"], &[]);
        assert_eq!(files.found(main, reading, late), None);
        let after = files
            .snapshot(main, RunId::from_random_bits(1))
            .expect("known");
        assert_eq!(after.revision, revision, "a revision never goes back");
        assert_eq!(*after.state, FileList::Reading);
    }

    #[test]
    fn an_earlier_reading_is_not_heard() {
        let main = Path::new(MAIN);
        let (mut files, first) = followed();
        files.found(main, first, first_found(&["a"]));

        let again = files.read_again();

        let [Step::Read { before, .. }] = again.as_slice() else {
            panic!("not read: {again:?}");
        };
        assert_eq!(
            **before,
            list(&["a"]),
            "what it finds is compared with this"
        );
        assert_eq!(files.found(main, first, found(&["a"], &["old"])), None);
    }

    #[test]
    fn a_worktree_that_goes_is_said_to_be_gone_and_is_read_when_it_is_back() {
        let main = Path::new(MAIN);
        let (mut files, reading) = followed();
        files.found(main, reading, first_found(&["a"]));

        let (gone, published) = files.listed(BTreeSet::new());
        let (back, _) = files.listed(worktrees());

        assert_eq!(gone, [Step::Stop { path: main.into() }]);
        assert!(matches!(
            published.as_slice(),
            [(
                _,
                _,
                FileListChange::Stated {
                    list: FileList::Unavailable { .. }
                }
            )]
        ));
        assert!(matches!(back.as_slice(), [Step::Read { .. }]));
    }

    #[test]
    fn a_path_that_is_no_worktree_is_neither_read_nor_known() {
        let mut files = Files::default();
        let etc = Path::new("/etc");

        assert_eq!(files.followed(etc, Followed::BySomebody), None);
        assert_eq!(files.snapshot(etc, RunId::from_random_bits(1)), None);
        assert_eq!(files.listed(worktrees()), (vec![], vec![]));
        assert_eq!(files.followed(etc, Followed::ByNobody), None);
    }

    #[test]
    fn a_worktree_that_was_followed_before_the_tree_had_it_is_read_once_it_does() {
        let main = Path::new(MAIN);
        let run = RunId::from_random_bits(1);
        let mut files = Files::default();

        let too_early = files.followed(main, Followed::BySomebody);
        let (steps, _) = files.listed(worktrees());
        let known = files.snapshot(main, run).expect("known");

        assert_eq!(too_early, None);
        let [Step::Read { reading, .. }] = steps.as_slice() else {
            panic!("not read: {steps:?}");
        };
        assert_eq!(*known.state, FileList::Reading);
        assert!(files.found(main, *reading, first_found(&["a"])).is_some());
        let read = files.snapshot(main, run).expect("known");
        assert_eq!(*read.state, list(&["a"]));
    }
}
