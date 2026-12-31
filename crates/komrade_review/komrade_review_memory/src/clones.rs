//! Review's clones in memory.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use exn::{OptionExt, ResultExt};
use komrade_kernel::Repository;
use komrade_review::{
    BaseRead, ChangeDiff, ChangeHead, Clones, CommitId, CommitRange, CommitsSince, FetchError,
    FetchedHead, FileAtHead, HeadToFetch, PatchUpTo, ReadError,
};
use tokio::sync::watch;

/// One head that the clones in memory hold: the commits that make its change, and what they change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryHead {
    pub repository: Repository,
    /// The head, and the commit it is compared with.
    pub range: CommitRange,
    pub diff: ChangeDiff,
}

/// The path of a file at a head of a repository.
type FileAt = (Repository, CommitId, String);

/// Review's clones from a list: they hold the heads they are told, and fetch nothing.
///
/// A head that they hold is there at once, and one that they do not hold cannot be fetched: nothing is behind them
/// to fetch from. It is what `komrade-dev` and the tests read every diff in.
/// One that they let go of is still there, as in a clone whose garbage nobody collected: fetching it keeps it again.
/// A clone is the same clones, so a test keeps one while review uses another.
#[derive(Debug, Clone, Default)]
pub struct MemoryClones {
    heads: Arc<Mutex<BTreeMap<(Repository, CommitId), MemoryHead>>>,
    /// The heads that they keep, and did not let go of.
    kept: Arc<Mutex<BTreeSet<(Repository, CommitId)>>>,
    files: Arc<Mutex<BTreeMap<FileAt, FileAtHead>>>,
    /// Every head that they were to fetch, also one that they do not have.
    fetches: Arc<Mutex<Vec<CommitId>>>,
    another_fetch: Arc<watch::Sender<AnotherFetch>>,
    /// Whether the next read finds them spoiled.
    spoiled: Arc<AtomicBool>,
}

/// Whether a fetch of something else is on its way into the clones.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AnotherFetch {
    #[default]
    None,
    /// A local head that the clones hold is there with its base unread, and whoever asks for one again waits.
    OnItsWay,
}

impl MemoryClones {
    /// Clones that hold `heads`.
    pub fn new(heads: impl IntoIterator<Item = MemoryHead>) -> Self {
        let clones = Self::default();
        for head in heads {
            clones.hold(head);
        }
        clones
    }

    /// The clones hold `head` from now on, in the place of what they held of that commit.
    pub fn hold(&self, head: MemoryHead) {
        let key = (head.repository.clone(), head.range.head.clone());
        self.keep(key.clone());
        self.heads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, head);
    }

    /// The clones do not hold `head` of `repository` any more, so it cannot be fetched either.
    pub fn lose(&self, repository: &Repository, head: &CommitId) {
        let key = (repository.clone(), head.clone());
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.remove(&key);
        let mut heads = self.heads.lock().unwrap_or_else(PoisonError::into_inner);
        heads.remove(&key);
    }

    /// `head`, a head or the base of one, has `file` at `path` from now on. It is read once the clones hold that head,
    /// and there is no other file.
    pub fn hold_file(
        &self,
        repository: &Repository,
        head: &CommitId,
        path: &str,
        file: FileAtHead,
    ) {
        let at = (repository.clone(), head.clone(), path.to_owned());
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(at, file);
    }

    /// The next read finds the clone spoiled, so it says that nothing is fetched. A fetch after that makes a new one.
    pub fn spoil(&self) {
        self.spoiled.store(true, Ordering::Relaxed);
    }

    /// Whether something else is being fetched from now on.
    pub fn fetch_another(&self, another: AnotherFetch) {
        self.another_fetch.send_replace(another);
    }

    /// Every head that they were to fetch, in the order in which they were asked.
    pub fn fetches(&self) -> Vec<CommitId> {
        let fetches = self.fetches.lock();
        fetches.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn keep(&self, head: (Repository, CommitId)) {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.insert(head);
    }

    fn held(&self, repository: &Repository, head: &CommitId) -> Option<MemoryHead> {
        self.heads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(repository.clone(), head.clone()))
            .cloned()
    }
}

impl Clones for MemoryClones {
    async fn fetch(&self, head: &HeadToFetch) -> exn::Result<FetchedHead, FetchError> {
        self.fetches
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(head.head.clone());
        let held = self
            .held(&head.repository, &head.head)
            .ok_or_raise(|| FetchError::Unreachable)?;
        self.keep((held.repository, held.range.head.clone()));
        let another = *self.another_fetch.borrow();
        Ok(FetchedHead {
            range: held.range,
            base: match (head.which, another) {
                (ChangeHead::Local, AnotherFetch::OnItsWay) => BaseRead::Waits,
                (ChangeHead::Local, AnotherFetch::None) | (ChangeHead::Pushed, _) => BaseRead::Done,
            },
        })
    }

    async fn fetch_again(&self, head: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
        let mut another = self.another_fetch.subscribe();
        let ended = another.wait_for(|it| *it == AnotherFetch::None).await;
        ended.or_raise(|| FetchError::Failed)?;
        Ok(self.fetch(head).await?.range)
    }

    async fn held(&self, head: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
        self.held(&head.repository, &head.head)
            .map(|held| held.range)
            .ok_or_raise(|| FetchError::SwitchedOff)
    }

    async fn read(
        &self,
        repository: &Repository,
        range: &CommitRange,
    ) -> exn::Result<ChangeDiff, ReadError> {
        let is_spoiled = self.spoiled.swap(false, Ordering::Relaxed);
        let held = self
            .held(repository, &range.head)
            .filter(|held| held.range == *range && !is_spoiled)
            .ok_or_raise(|| ReadError::NotFetched)?;
        Ok(held.diff)
    }

    async fn read_patch(
        &self,
        repository: &Repository,
        range: &CommitRange,
        most_bytes: usize,
    ) -> exn::Result<PatchUpTo, ReadError> {
        let ChangeDiff { patch, .. } = self.read(repository, range).await?;
        Ok(match patch.len() > most_bytes {
            true => PatchUpTo::TooLarge,
            false => PatchUpTo::Whole(patch),
        })
    }

    async fn file(
        &self,
        repository: &Repository,
        head: &CommitId,
        path: &str,
    ) -> exn::Result<Option<FileAtHead>, ReadError> {
        self.held(repository, head)
            .ok_or_raise(|| ReadError::NotFetched)?;
        let at = (repository.clone(), head.clone(), path.to_owned());
        let files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(files.get(&at).cloned())
    }

    async fn file_at_base(
        &self,
        repository: &Repository,
        range: &CommitRange,
        path: &str,
    ) -> exn::Result<Option<FileAtHead>, ReadError> {
        self.held(repository, &range.head)
            .filter(|held| held.range == *range)
            .ok_or_raise(|| ReadError::NotFetched)?;
        let at = (repository.clone(), range.base.clone(), path.to_owned());
        let files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(files.get(&at).cloned())
    }

    /// Counts in the commits of the held head `to`: from its base, from one of its commits, or from itself.
    /// Any other commit is no ancestor of it, as far as the clones know.
    async fn count(
        &self,
        repository: &Repository,
        from: &CommitId,
        to: &CommitId,
    ) -> exn::Result<CommitsSince, ReadError> {
        let held = self
            .held(repository, to)
            .ok_or_raise(|| ReadError::NotFetched)?;
        let commits = &held.diff.commits;
        let counted = |past: usize| CommitsSince::Counted(u32::try_from(past).unwrap_or(u32::MAX));
        if *from == held.range.base {
            return Ok(counted(commits.len()));
        }
        if from == to {
            return Ok(counted(0));
        }
        Ok(match commits.iter().position(|commit| commit.id == *from) {
            Some(at) => counted(commits.len() - at - 1),
            None => CommitsSince::NotAnAncestor,
        })
    }

    async fn heads(&self, repository: &Repository) -> exn::Result<Vec<CommitId>, ReadError> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let of_it = kept.iter().filter(|(of, _)| of == repository);
        Ok(of_it.map(|(_, head)| head.clone()).collect())
    }

    async fn let_go(
        &self,
        repository: &Repository,
        heads: &[CommitId],
    ) -> exn::Result<(), ReadError> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(of, head)| of != repository || !heads.contains(head));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use komrade_review::{BranchName, ChangeHead, FetchSource};

    use super::*;

    fn repository() -> Repository {
        "example.com/acme/widgets".parse().expect("a repository")
    }

    fn commit(digit: &str) -> CommitId {
        CommitId::new(&digit.repeat(40)).expect("a commit")
    }

    fn head() -> MemoryHead {
        MemoryHead {
            repository: repository(),
            range: CommitRange {
                base: commit("a"),
                head: commit("b"),
            },
            diff: ChangeDiff {
                commits: Vec::new(),
                patch: "diff --git a/one.txt b/one.txt\n".to_owned(),
            },
        }
    }

    fn wanted(head: CommitId) -> HeadToFetch {
        HeadToFetch {
            repository: repository(),
            source: FetchSource {
                address: "https://example.com/acme/widgets.git".to_owned(),
                head_ref: "refs/pull/7/head".to_owned(),
            },
            which: ChangeHead::Pushed,
            head,
            base: BranchName::new("main").expect("a branch"),
        }
    }

    #[tokio::test]
    async fn a_head_that_is_held_is_there_with_its_diff() {
        let clones = MemoryClones::new([head()]);

        let fetched = clones.fetch(&wanted(commit("b"))).await.expect("held");
        let range = fetched.range;
        let diff = clones.read(&repository(), &range).await.expect("read");

        assert_eq!(range, head().range);
        assert_eq!(diff, head().diff);
    }

    #[tokio::test]
    async fn a_head_that_is_not_held_cannot_be_fetched_until_the_clones_are_told_to_hold_it() {
        let clones = MemoryClones::default();

        let error = clones
            .fetch(&wanted(commit("b")))
            .await
            .expect_err("nothing to fetch from");
        assert_eq!(*error, FetchError::Unreachable);

        clones.hold(head());
        let fetched = clones.fetch(&wanted(commit("b"))).await.expect("held");
        assert_eq!(fetched.range, head().range);
    }

    #[tokio::test]
    async fn a_head_that_was_let_go_is_read_as_before_and_kept_again_once_it_is_fetched() {
        let clones = MemoryClones::new([head()]);
        let kept = async || clones.heads(&repository()).await.expect("listed");
        assert_eq!(kept().await, [commit("b")]);

        let let_go = clones.let_go(&repository(), &[commit("b")]).await;
        let_go.expect("let go");
        assert_eq!(kept().await, []);
        let diff = clones.read(&repository(), &head().range).await;
        assert_eq!(diff.expect("its commits are there"), head().diff);

        clones.fetch(&wanted(commit("b"))).await.expect("held");
        assert_eq!(kept().await, [commit("b")]);
    }

    #[tokio::test]
    async fn a_range_that_is_not_the_one_of_a_held_head_is_not_read() {
        let clones = MemoryClones::new([head()]);
        let other_base = CommitRange {
            base: commit("c"),
            head: commit("b"),
        };

        let error = clones
            .read(&repository(), &other_base)
            .await
            .expect_err("not held");

        assert_eq!(*error, ReadError::NotFetched);
    }

    #[tokio::test]
    async fn the_commits_of_a_held_head_are_counted_from_its_base_one_of_them_or_itself() {
        let commit_of = |id: CommitId| komrade_review::Commit {
            id,
            title: "a step".to_owned(),
            author: "Ada".to_owned(),
            authored_at: chrono::DateTime::UNIX_EPOCH,
        };
        let mut held = head();
        held.diff.commits = vec![commit_of(commit("d")), commit_of(commit("b"))];
        let clones = MemoryClones::new([held]);
        let count = async |from: &str| {
            clones
                .count(&repository(), &commit(from), &commit("b"))
                .await
                .expect("held")
        };

        assert_eq!(count("a").await, CommitsSince::Counted(2));
        assert_eq!(count("d").await, CommitsSince::Counted(1));
        assert_eq!(count("b").await, CommitsSince::Counted(0));
        assert_eq!(count("e").await, CommitsSince::NotAnAncestor);
        let not_held = clones
            .count(&repository(), &commit("a"), &commit("e"))
            .await
            .expect_err("not held");
        assert_eq!(*not_held, ReadError::NotFetched);
    }
}
