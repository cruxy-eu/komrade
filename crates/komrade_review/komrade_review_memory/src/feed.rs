//! The feed of a forge in memory.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use exn::Exn;
use komrade_review::{Delivery, FeedError, ForgeHost, PullRequestFeed, PullRequestSummary};

use crate::queue::Queue;

/// The feed of a forge from a list: the open pull requests that concern me there.
///
/// It delivers its whole list when it is told to work after a rest, when it is asked now,
/// and when the list changes while it works, as a forge that tells.
/// A [silent](Self::silent) feed delivers nothing, as a forge that never answers.
///
/// A clone is the same feed, so a test keeps one while review uses another.
#[derive(Clone)]
pub struct MemoryFeed {
    shared: Arc<Shared>,
}

struct Shared {
    host: ForgeHost,
    forge: Mutex<Forge>,
    delivered: Queue<Result<Delivery, FeedError>>,
}

struct Forge {
    pull_requests: Vec<PullRequestSummary>,
    working: bool,
    silent: bool,
}

impl MemoryFeed {
    /// The forge of `host`, with these open pull requests.
    pub fn new(
        host: ForgeHost,
        pull_requests: impl IntoIterator<Item = PullRequestSummary>,
    ) -> Self {
        Self::with(host, pull_requests.into_iter().collect(), false)
    }

    /// A forge that never answers.
    pub fn silent(host: ForgeHost) -> Self {
        Self::with(host, Vec::new(), true)
    }

    fn with(host: ForgeHost, pull_requests: Vec<PullRequestSummary>, silent: bool) -> Self {
        Self {
            shared: Arc::new(Shared {
                host,
                forge: Mutex::new(Forge {
                    pull_requests,
                    working: false,
                    silent,
                }),
                delivered: Queue::new(),
            }),
        }
    }

    /// The forge has these open pull requests from now on. They are delivered at once while the feed works.
    pub fn set(&self, pull_requests: impl IntoIterator<Item = PullRequestSummary>) {
        let mut forge = self.forge();
        forge.pull_requests = pull_requests.into_iter().collect();
        if forge.working {
            self.deliver(&forge);
        }
    }

    /// The next question to the forge fails with `error`, whatever it asks.
    pub fn fail(&self, error: FeedError) {
        self.shared.delivered.push(Err(error));
    }

    fn deliver(&self, forge: &Forge) {
        if forge.silent {
            return;
        }
        self.shared.delivered.push(Ok(Delivery {
            host: self.shared.host.clone(),
            pull_requests: forge.pull_requests.clone(),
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
    async fn work(&self) {
        let mut forge = self.forge();
        if !std::mem::replace(&mut forge.working, true) {
            self.deliver(&forge);
        }
    }

    async fn rest(&self) {
        self.forge().working = false;
    }

    async fn ask_now(&self) {
        self.deliver(&self.forge());
    }

    async fn next(&self) -> exn::Result<Delivery, FeedError> {
        self.shared.delivered.next().await.map_err(Exn::new)
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use komrade_review::{BranchName, Checks, CommitId, Concern, FetchSource, PullRequestNumber};

    use super::*;

    fn host() -> ForgeHost {
        ForgeHost::new("example.com").unwrap()
    }

    const WIDGETS: &str = "example.com/acme/widgets";

    fn pull_request(number: u64) -> PullRequestSummary {
        PullRequestSummary {
            repository: WIDGETS.parse().unwrap(),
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
            url: format!("https://{WIDGETS}/pull/{number}"),
            concern: Some(Concern::OpenedByMe),
            fetch: FetchSource {
                address: format!("https://{WIDGETS}.git"),
                head_ref: format!("refs/pull/{number}/head"),
            },
            stack: None,
        }
    }

    fn delivery(pull_requests: Vec<PullRequestSummary>) -> Delivery {
        Delivery {
            host: host(),
            pull_requests,
        }
    }

    #[tokio::test]
    async fn a_resting_feed_delivers_its_forge_once_it_works_and_each_new_list_after() {
        let feed = MemoryFeed::new(host(), [pull_request(1)]);
        feed.set([pull_request(2)]);

        feed.work().await;
        feed.work().await;
        feed.set([pull_request(3)]);

        assert_eq!(feed.next().await.unwrap(), delivery(vec![pull_request(2)]));
        assert_eq!(feed.next().await.unwrap(), delivery(vec![pull_request(3)]));
    }

    #[tokio::test]
    async fn a_feed_that_rests_delivers_only_when_it_is_asked_now() {
        let feed = MemoryFeed::new(host(), []);
        feed.work().await;
        feed.next().await.unwrap();

        feed.rest().await;
        feed.set([pull_request(1)]);
        feed.set([pull_request(2)]);
        feed.ask_now().await;

        assert_eq!(feed.next().await.unwrap(), delivery(vec![pull_request(2)]));
    }

    #[tokio::test]
    async fn a_failure_is_handed_over_in_its_turn() {
        let feed = MemoryFeed::new(host(), []);
        let unreachable = FeedError::Unreachable {
            reason: "the network is down".into(),
        };

        feed.fail(unreachable.clone());

        assert_eq!(*feed.next().await.unwrap_err(), unreachable);
    }
}
