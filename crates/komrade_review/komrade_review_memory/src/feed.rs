//! The feed of a forge in memory.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use exn::Exn;
use komrade_kernel::Repository;
use komrade_review::{Delivery, FeedError, PullRequestFeed, PullRequestSummary};

use crate::queue::Queue;

/// The feed of a forge from a list: the open pull requests of each repository.
///
/// It delivers a followed repository when it is told to work, when it starts to follow one while it works,
/// and when it is asked for one now. A repository that the list does not name has no open pull request.
/// A [silent](Self::silent) feed delivers nothing, as a forge that never answers.
///
/// A clone is the same feed, so a test keeps one while review uses another.
#[derive(Clone)]
pub struct MemoryFeed {
    shared: Arc<Shared>,
}

struct Shared {
    forge: Mutex<Forge>,
    delivered: Queue<Result<Delivery, FeedError>>,
}

struct Forge {
    pull_requests: BTreeMap<Repository, Vec<PullRequestSummary>>,
    followed: BTreeSet<Repository>,
    working: bool,
    silent: bool,
}

impl MemoryFeed {
    /// A forge with these open pull requests, one delivery for each repository that has some.
    pub fn new(deliveries: impl IntoIterator<Item = Delivery>) -> Self {
        Self::with(deliveries, false)
    }

    /// A forge that never answers.
    pub fn silent() -> Self {
        Self::with([], true)
    }

    fn with(deliveries: impl IntoIterator<Item = Delivery>, silent: bool) -> Self {
        let pull_requests = deliveries
            .into_iter()
            .map(|delivery| (delivery.repository, delivery.pull_requests))
            .collect();
        Self {
            shared: Arc::new(Shared {
                forge: Mutex::new(Forge {
                    pull_requests,
                    followed: BTreeSet::new(),
                    working: false,
                    silent,
                }),
                delivered: Queue::new(),
            }),
        }
    }

    /// The forge has these open pull requests of a repository from now on.
    /// A followed repository is delivered at once while the feed works.
    pub fn set(&self, delivery: Delivery) {
        let mut forge = self.forge();
        forge
            .pull_requests
            .insert(delivery.repository.clone(), delivery.pull_requests);
        if forge.working && forge.followed.contains(&delivery.repository) {
            self.deliver(&forge, delivery.repository);
        }
    }

    /// The next question to the forge fails with `error`, whatever it asks.
    pub fn fail(&self, error: FeedError) {
        self.shared.delivered.push(Err(error));
    }

    fn deliver(&self, forge: &Forge, repository: Repository) {
        if forge.silent {
            return;
        }
        let pull_requests = forge
            .pull_requests
            .get(&repository)
            .cloned()
            .unwrap_or_default();
        self.shared.delivered.push(Ok(Delivery {
            repository,
            pull_requests,
        }));
    }

    fn forge(&self) -> MutexGuard<'_, Forge> {
        self.shared
            .forge
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl PullRequestFeed for MemoryFeed {
    async fn follow(&self, repositories: BTreeSet<Repository>) {
        let mut forge = self.forge();
        let new: Vec<Repository> = repositories.difference(&forge.followed).cloned().collect();
        forge.followed = repositories;
        if forge.working {
            for repository in new {
                self.deliver(&forge, repository);
            }
        }
    }

    async fn work(&self) {
        let mut forge = self.forge();
        forge.working = true;
        for repository in forge.followed.clone() {
            self.deliver(&forge, repository);
        }
    }

    async fn rest(&self) {
        self.forge().working = false;
    }

    async fn ask_now(&self, repository: Repository) {
        let forge = self.forge();
        if forge.followed.contains(&repository) {
            self.deliver(&forge, repository);
        }
    }

    async fn next(&self) -> exn::Result<Delivery, FeedError> {
        self.shared.delivered.next().await.map_err(Exn::new)
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use komrade_review::{BranchName, Checks, CommitId, PullRequestNumber};

    use super::*;

    fn widgets() -> Repository {
        "example.com/acme/widgets".parse().unwrap()
    }

    fn gadgets() -> Repository {
        "example.com/acme/gadgets".parse().unwrap()
    }

    fn pull_request(number: u64) -> PullRequestSummary {
        PullRequestSummary {
            number: PullRequestNumber::new(number).unwrap(),
            title: format!("change {number}"),
            author: "someone".into(),
            draft: false,
            head: BranchName::new(&format!("feature/{number}")).unwrap(),
            head_commit: CommitId::new(&"1".repeat(40)).unwrap(),
            base: BranchName::new("main").unwrap(),
            from_fork: false,
            checks: Checks::default(),
            updated_at: chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap(),
            url: format!("https://example.com/acme/widgets/pull/{number}"),
        }
    }

    fn delivery(repository: Repository, pull_requests: Vec<PullRequestSummary>) -> Delivery {
        Delivery {
            repository,
            pull_requests,
        }
    }

    #[tokio::test]
    async fn a_resting_feed_delivers_once_it_works_and_what_it_starts_to_follow_after() {
        let feed = MemoryFeed::new([delivery(widgets(), vec![pull_request(1)])]);
        feed.follow(BTreeSet::from([widgets()])).await;

        feed.work().await;
        feed.follow(BTreeSet::from([widgets(), gadgets()])).await;

        assert_eq!(
            feed.next().await.unwrap(),
            delivery(widgets(), vec![pull_request(1)])
        );
        assert_eq!(feed.next().await.unwrap(), delivery(gadgets(), Vec::new()));
    }

    #[tokio::test]
    async fn a_new_list_is_delivered_while_the_feed_works_and_asked_for_while_it_rests() {
        let feed = MemoryFeed::new([]);
        feed.follow(BTreeSet::from([widgets()])).await;
        feed.work().await;
        feed.next().await.unwrap();

        feed.set(delivery(widgets(), vec![pull_request(1)]));
        feed.rest().await;
        feed.set(delivery(widgets(), vec![pull_request(2)]));
        feed.ask_now(gadgets()).await;
        feed.ask_now(widgets()).await;

        assert_eq!(
            feed.next().await.unwrap(),
            delivery(widgets(), vec![pull_request(1)])
        );
        assert_eq!(
            feed.next().await.unwrap(),
            delivery(widgets(), vec![pull_request(2)])
        );
    }

    #[tokio::test]
    async fn a_failure_is_handed_over_in_its_turn() {
        let feed = MemoryFeed::new([]);
        let unreachable = FeedError::Unreachable {
            repository: widgets(),
            reason: "the network is down".into(),
        };

        feed.fail(unreachable.clone());

        assert_eq!(*feed.next().await.unwrap_err(), unreachable);
    }
}
