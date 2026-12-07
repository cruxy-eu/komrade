//! The stores of review in store.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use exn::Exn;
use komrade_review::{
    ForgeHost, KnownPullRequests, KnownPullRequestsStore, KnownPullRequestsStoreError, ReviewStores,
};

/// The stores of review in memory: everything they hold is gone when they are.
///
/// A clone is the same stores, so a test keeps one while review uses another,
/// and a review that is started over a clone starts from what the one before it kept.
#[derive(Clone, Default)]
pub struct MemoryStores {
    known_pull_requests: MemoryKnownPullRequestsStore,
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
        }
    }
}

impl ReviewStores for MemoryStores {
    type KnownPullRequestsStore = MemoryKnownPullRequestsStore;

    fn known_pull_requests(&self) -> &MemoryKnownPullRequestsStore {
        &self.known_pull_requests
    }
}

/// What each forge last said, in store. A clone is the same store.
#[derive(Clone, Default)]
pub struct MemoryKnownPullRequestsStore {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    known: Mutex<BTreeMap<ForgeHost, KnownPullRequests>>,
    unavailable: bool,
}

impl MemoryKnownPullRequestsStore {
    /// A store that holds nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that fails whatever it is asked, as a database that is gone.
    pub fn unavailable() -> Self {
        Self {
            shared: Arc::new(Shared {
                known: Mutex::default(),
                unavailable: true,
            }),
        }
    }

    /// Every root that is kept now, by the host of its forge.
    pub fn kept(&self) -> Vec<KnownPullRequests> {
        self.known().values().cloned().collect()
    }

    /// What is kept, when the store can be used.
    fn available(
        &self,
    ) -> exn::Result<
        MutexGuard<'_, BTreeMap<ForgeHost, KnownPullRequests>>,
        KnownPullRequestsStoreError,
    > {
        if self.shared.unavailable {
            return Err(Exn::new(KnownPullRequestsStoreError::Failed));
        }
        Ok(self.known())
    }

    fn known(&self) -> MutexGuard<'_, BTreeMap<ForgeHost, KnownPullRequests>> {
        self.shared
            .known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl KnownPullRequestsStore for MemoryKnownPullRequestsStore {
    async fn load(&self) -> exn::Result<Vec<KnownPullRequests>, KnownPullRequestsStoreError> {
        Ok(self.available()?.values().cloned().collect())
    }

    async fn save(
        &self,
        known: &KnownPullRequests,
    ) -> exn::Result<(), KnownPullRequestsStoreError> {
        self.available()?
            .insert(known.host().clone(), known.clone());
        Ok(())
    }

    async fn forget(&self, host: &ForgeHost) -> exn::Result<(), KnownPullRequestsStoreError> {
        self.available()?.remove(host);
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
    async fn a_store_keeps_the_last_root_of_each_forge_until_it_is_dropped() {
        let stores = MemoryStores::new();
        let store = stores.known_pull_requests();
        let (first, last) = (known(FORGE, 2), known(FORGE, 5));

        store.save(&first).await.unwrap();
        store.save(&known(ANOTHER_FORGE, 3)).await.unwrap();
        store.save(&last).await.unwrap();
        store.forget(&forge(ANOTHER_FORGE)).await.unwrap();
        store.forget(&forge(ANOTHER_FORGE)).await.unwrap();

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
        let forgotten = store.forget(&forge(FORGE)).await;

        assert_eq!(
            loaded.err().as_deref(),
            Some(&KnownPullRequestsStoreError::Failed)
        );
        assert_eq!(
            saved.err().as_deref(),
            Some(&KnownPullRequestsStoreError::Failed)
        );
        assert_eq!(
            forgotten.err().as_deref(),
            Some(&KnownPullRequestsStoreError::Failed)
        );
    }
}
