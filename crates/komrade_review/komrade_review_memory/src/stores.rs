//! The stores of review in memory.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use exn::Exn;
use komrade_review::{
    ChangeId, ChangeMarks, ChangeMarksStore, ChangeMarksStoreError, ForgeHost, KnownPullRequests,
    KnownPullRequestsStore, KnownPullRequestsStoreError, ReviewStores,
};

/// The stores of review in memory: everything they hold is gone when they are.
///
/// A clone is the same stores, so a test keeps one while review uses another,
/// and a review that is started over a clone starts from what the one before it kept.
#[derive(Clone, Default)]
pub struct MemoryStores {
    known_pull_requests: MemoryKnownPullRequestsStore,
    change_marks: MemoryChangeMarksStore,
}

impl MemoryStores {
    /// Stores that hold nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores that cannot be read or written, as a database that is gone.
    pub fn unavailable() -> Self {
        Self {
            known_pull_requests: MemoryKnownPullRequestsStore::unavailable(),
            change_marks: MemoryChangeMarksStore::unavailable(),
        }
    }
}

impl ReviewStores for MemoryStores {
    type KnownPullRequestsStore = MemoryKnownPullRequestsStore;
    type ChangeMarksStore = MemoryChangeMarksStore;

    fn known_pull_requests(&self) -> &MemoryKnownPullRequestsStore {
        &self.known_pull_requests
    }

    fn change_marks(&self) -> &MemoryChangeMarksStore {
        &self.change_marks
    }
}

/// Roots of one kind in memory, by what names each, or a store that fails whatever it is asked.
struct Roots<K, V> {
    held: Mutex<BTreeMap<K, V>>,
    unavailable: bool,
}

impl<K, V> Default for Roots<K, V> {
    fn default() -> Self {
        Self {
            held: Mutex::default(),
            unavailable: false,
        }
    }
}

impl<K: Ord, V: Clone> Roots<K, V> {
    fn unavailable() -> Self {
        Self {
            held: Mutex::default(),
            unavailable: true,
        }
    }

    fn held(&self) -> MutexGuard<'_, BTreeMap<K, V>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is held, when the store can be used, or `failed`.
    fn available<E: std::error::Error + Send + Sync + 'static>(
        &self,
        failed: E,
    ) -> exn::Result<MutexGuard<'_, BTreeMap<K, V>>, E> {
        if self.unavailable {
            return Err(Exn::new(failed));
        }
        Ok(self.held())
    }
}

/// What each forge last said, in memory. A clone is the same store.
#[derive(Clone, Default)]
pub struct MemoryKnownPullRequestsStore {
    roots: Arc<Roots<ForgeHost, KnownPullRequests>>,
}

impl MemoryKnownPullRequestsStore {
    /// A store that holds nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that fails whatever it is asked, as a database that is gone.
    pub fn unavailable() -> Self {
        Self {
            roots: Arc::new(Roots::unavailable()),
        }
    }

    /// Every root that is kept now, by the host of its forge.
    pub fn kept(&self) -> Vec<KnownPullRequests> {
        self.roots.held().values().cloned().collect()
    }
}

impl KnownPullRequestsStore for MemoryKnownPullRequestsStore {
    async fn load(&self) -> exn::Result<Vec<KnownPullRequests>, KnownPullRequestsStoreError> {
        let held = self.roots.available(KnownPullRequestsStoreError::Failed)?;
        Ok(held.values().cloned().collect())
    }

    async fn save(
        &self,
        known: &KnownPullRequests,
    ) -> exn::Result<(), KnownPullRequestsStoreError> {
        self.roots
            .available(KnownPullRequestsStoreError::Failed)?
            .insert(known.host().clone(), known.clone());
        Ok(())
    }

    async fn remove(&self, host: &ForgeHost) -> exn::Result<(), KnownPullRequestsStoreError> {
        self.roots
            .available(KnownPullRequestsStoreError::Failed)?
            .remove(host);
        Ok(())
    }
}

/// The marks of each change, in memory. A clone is the same store.
#[derive(Clone, Default)]
pub struct MemoryChangeMarksStore {
    roots: Arc<Roots<ChangeId, ChangeMarks>>,
}

impl MemoryChangeMarksStore {
    /// A store that holds nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that fails whatever it is asked, as a database that is gone.
    pub fn unavailable() -> Self {
        Self {
            roots: Arc::new(Roots::unavailable()),
        }
    }

    /// Every root that is kept now, by its change.
    pub fn kept(&self) -> Vec<ChangeMarks> {
        self.roots.held().values().cloned().collect()
    }
}

impl ChangeMarksStore for MemoryChangeMarksStore {
    async fn load(&self) -> exn::Result<Vec<ChangeMarks>, ChangeMarksStoreError> {
        let held = self.roots.available(ChangeMarksStoreError::Failed)?;
        Ok(held.values().cloned().collect())
    }

    async fn save(&self, marks: &ChangeMarks) -> exn::Result<(), ChangeMarksStoreError> {
        self.roots
            .available(ChangeMarksStoreError::Failed)?
            .insert(marks.change().clone(), marks.clone());
        Ok(())
    }

    async fn remove(&self, change: &ChangeId) -> exn::Result<(), ChangeMarksStoreError> {
        self.roots
            .available(ChangeMarksStoreError::Failed)?
            .remove(change);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use komrade_review::SourceStatus;

    use super::*;

    const FORGE: &str = "example.com";
    const ANOTHER_FORGE: &str = "elsewhere.example";

    fn forge(host: &str) -> ForgeHost {
        ForgeHost::new(host).unwrap()
    }

    /// What the forge of `host` said at `minute` past nine, when it had no pull request for me.
    fn known(host: &str, minute: u32) -> KnownPullRequests {
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 11, 30, 9, minute, 0)
            .unwrap();
        KnownPullRequests::new(forge(host), [], SourceStatus::Current { at })
    }

    #[tokio::test]
    async fn a_store_keeps_the_last_root_of_each_forge_until_it_is_removed() {
        let stores = MemoryStores::new();
        let store = stores.known_pull_requests();
        let (first, last) = (known(FORGE, 2), known(FORGE, 5));

        store.save(&first).await.unwrap();
        store.save(&known(ANOTHER_FORGE, 3)).await.unwrap();
        store.save(&last).await.unwrap();
        store.remove(&forge(ANOTHER_FORGE)).await.unwrap();
        store.remove(&forge(ANOTHER_FORGE)).await.unwrap();

        let loaded = store.load().await.unwrap();
        assert_eq!(loaded, stores.clone().known_pull_requests().kept());
        assert_eq!(loaded, [last]);
    }

    #[tokio::test]
    async fn a_store_that_is_unavailable_fails_whatever_it_is_asked() {
        let stores = MemoryStores::unavailable();
        let store = stores.known_pull_requests();

        let loaded = store.load().await;
        let saved = store.save(&known(FORGE, 2)).await;
        let removed = store.remove(&forge(FORGE)).await;

        assert_eq!(
            loaded.err().as_deref(),
            Some(&KnownPullRequestsStoreError::Failed)
        );
        assert_eq!(
            saved.err().as_deref(),
            Some(&KnownPullRequestsStoreError::Failed)
        );
        assert_eq!(
            removed.err().as_deref(),
            Some(&KnownPullRequestsStoreError::Failed)
        );
    }

    fn marks(branch: &str, read: &str) -> ChangeMarks {
        let change = ChangeId {
            repository: "example.com/acme/widgets".parse().unwrap(),
            branch: komrade_review::BranchName::new(branch).unwrap(),
        };
        let read = komrade_review::CommitId::new(&read.repeat(40)).unwrap();
        ChangeMarks::new(change, Some(read), None)
    }

    #[tokio::test]
    async fn a_store_keeps_the_last_marks_of_each_change_until_they_are_removed() {
        let stores = MemoryStores::new();
        let store = stores.change_marks();
        let (first, last, other) = (
            marks("feature/one", "1"),
            marks("feature/one", "2"),
            marks("feature/two", "1"),
        );

        store.save(&first).await.unwrap();
        store.save(&other).await.unwrap();
        store.save(&last).await.unwrap();
        store.remove(other.change()).await.unwrap();
        store.remove(other.change()).await.unwrap();

        let loaded = store.load().await.unwrap();
        assert_eq!(loaded, stores.clone().change_marks().kept());
        assert_eq!(loaded, [last]);
    }

    #[tokio::test]
    async fn a_marks_store_that_is_unavailable_fails_whatever_it_is_asked() {
        let stores = MemoryStores::unavailable();
        let store = stores.change_marks();
        let marks = marks("feature/one", "1");

        let failed = [
            store.load().await.err(),
            store.save(&marks).await.err(),
            store.remove(marks.change()).await.err(),
        ];

        for error in failed {
            assert_eq!(error.as_deref(), Some(&ChangeMarksStoreError::Failed));
        }
    }
}
