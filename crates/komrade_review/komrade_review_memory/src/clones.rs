//! Review's clones in memory.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use exn::OptionExt;
use komrade_kernel::Repository;
use komrade_review::{
    ChangeDiff, Clones, CommitId, CommitRange, FetchError, HeadToFetch, ReadError,
};

/// One head that the clones in memory hold: the commits that make its change, and what they change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryHead {
    pub repository: Repository,
    /// The head, and the commit it is compared with.
    pub range: CommitRange,
    pub diff: ChangeDiff,
}

/// Review's clones from a list: they hold the heads they are told, and fetch nothing.
///
/// A head that they hold is there at once, and one that they do not hold cannot be fetched: nothing is behind them
/// to fetch from. It is what `komrade-dev` and the tests read every diff in.
/// A clone is the same clones, so a test keeps one while review uses another.
#[derive(Debug, Clone, Default)]
pub struct MemoryClones {
    heads: Arc<Mutex<BTreeMap<(Repository, CommitId), MemoryHead>>>,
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
        self.heads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, head);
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
    async fn fetch(&self, head: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
        let held = self
            .held(&head.repository, &head.head)
            .ok_or_raise(|| FetchError::Unreachable)?;
        Ok(held.range)
    }

    async fn read(
        &self,
        repository: &Repository,
        range: &CommitRange,
    ) -> exn::Result<ChangeDiff, ReadError> {
        let held = self
            .held(repository, &range.head)
            .filter(|held| held.range == *range)
            .ok_or_raise(|| ReadError::NotFetched)?;
        Ok(held.diff)
    }
}

#[cfg(test)]
mod tests {
    use komrade_review::{BranchName, FetchSource};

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
            head,
            base: BranchName::new("main").expect("a branch"),
        }
    }

    #[tokio::test]
    async fn a_head_that_is_held_is_there_with_its_diff() {
        let clones = MemoryClones::new([head()]);

        let range = clones.fetch(&wanted(commit("b"))).await.expect("held");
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
        assert_eq!(
            clones.fetch(&wanted(commit("b"))).await.expect("held"),
            head().range
        );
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
}
