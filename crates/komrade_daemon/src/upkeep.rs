//! Has review work while the daemon is active and rest while it is idle, and ask GitHub or not, as [`Polling`] says.
//!
//! Review says who looks at it, which keeps the daemon active. The rows of the inbox work and rest with it, and the
//! workspaces look for what is in no project for as long as the rows work.

use std::sync::{Arc, Weak};
use std::time::Duration;

use komrade_review::{ForgeHost, ForgeSwitch};
use komrade_review_server::{ReviewServer, Upkeep};
use tokio::time::Instant;

use crate::activity::Attention;
use crate::control::Mounted;
use crate::polling::Polling;

const GITHUB: &str = "github.com";

/// How often the forges are asked after somebody started the daemon, while nobody looks: nothing else would have them
/// asked then. Whoever looks has them asked by what they do, and a look that ended asks for nothing.
const ASK_FORGES_EVERY: Duration = Duration::from_secs(5 * 60);

/// What the daemon was last told, and who looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Said {
    attention: Attention,
    /// When it was told to start: each time has the forges asked at once.
    started: Option<Instant>,
    github: bool,
}

impl Said {
    fn by(polling: &Polling) -> Self {
        Self {
            attention: polling.attention(),
            started: polling.started(),
            github: polling.github(),
        }
    }

    fn is_active(&self) -> bool {
        !matches!(self.attention, Attention::Idle | Attention::Stopped)
    }
}

/// Has `review` do as `polling` says now.
pub(crate) fn tell(review: &ReviewServer, polling: &Polling) {
    carry_out(review, Said::by(polling));
}

fn carry_out(review: &ReviewServer, said: Said) {
    if let Ok(github) = ForgeHost::new(GITHUB) {
        // Before review works: a GitHub that is switched off is not asked first.
        review.switch_forge(
            github,
            match said.github {
                true => ForgeSwitch::On,
                false => ForgeSwitch::Off,
            },
        );
    }
    review.keep_up(match said.attention {
        Attention::LookedAt | Attention::Started | Attention::Lingering => Upkeep::Always,
        Attention::Idle => Upkeep::WhileFollowed,
        Attention::Stopped => Upkeep::UntilLookedAt,
    });
}

/// Has the mounted review do as `polling` says each time that is something else, and tells `polling` who looks at
/// review, until review is gone.
pub(crate) async fn keep_up(polling: Arc<Polling>, mounted: Weak<Mounted>) {
    let review = |mounted: &Weak<Mounted>| mounted.upgrade()?.review.get().cloned();
    let Some(mut looks) = review(&mounted).map(|review| review.looks()) else {
        return;
    };
    // Whoever looks already is told of at once.
    looks.mark_changed();
    let mut seen_times = 0;
    let mut ask_at = None;
    let mut before: Option<Said> = None;
    loop {
        let said = Said::by(&polling);
        let Some(told) = review(&mounted) else {
            return;
        };
        carry_out(&told, said);
        let last_start = before.and_then(|before| before.started);
        if said.started.is_some() && said.started != last_start {
            ask_at = None;
            if before.is_some_and(|before| before.is_active()) {
                // Feeds that rested ask as they begin to work, and these did not rest.
                told.bring_up_to_date();
            }
        }
        // Nothing of review is held while this waits: it may end.
        drop(told);
        before = Some(said);
        // Counted from when it was started, or the last one left after that.
        ask_at = match said.attention {
            Attention::Started => ask_at.or_else(|| Some(Instant::now() + ASK_FORGES_EVERY)),
            Attention::LookedAt | Attention::Lingering | Attention::Idle | Attention::Stopped => {
                None
            }
        };
        let is_time_to_ask = async {
            match ask_at {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            changed = looks.changed() => {
                if changed.is_err() {
                    return;
                }
                let now = *looks.borrow_and_update();
                let began = std::mem::replace(&mut seen_times, now.times) != now.times;
                match (now.followers, began) {
                    (0, true) => {
                        polling.looked_at();
                        polling.left();
                    }
                    (0, false) => polling.left(),
                    (_, true) => polling.looked_at(),
                    // One of several left.
                    (_, false) => {}
                }
            }
            _ = polling.once_other(said, Said::by) => {}
            () = is_time_to_ask => {
                ask_at = None;
                if let Some(review) = review(&mounted) {
                    review.bring_up_to_date();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use komrade_control_server::{FeatureServer, SubjectServer};
    use komrade_fleet::MemoryPollingStore;
    use komrade_review_memory::{MemoryFeed, MemoryRows};

    use super::*;
    use crate::control::tests::review_of;

    const IDLE_AFTER: Duration = Duration::from_secs(900);

    /// A daemon with review over GitHub in memory, whose clock stands still but for what a test waits.
    struct Daemon {
        polling: Arc<Polling>,
        rows: MemoryRows,
        github: MemoryFeed,
        mounted: Arc<Mounted>,
    }

    impl Daemon {
        /// One that starts as `told` left the polling.
        async fn start(told: impl FnOnce(&Polling)) -> Self {
            Self::idle_after(IDLE_AFTER, told).await
        }

        /// The same, which goes idle after `idle_after`.
        async fn idle_after(idle_after: Duration, told: impl FnOnce(&Polling)) -> Self {
            let store = MemoryPollingStore::default();
            let before = Polling::restore(idle_after, store.clone()).await;
            told(&before);
            before.kept().await;
            let polling = Arc::new(Polling::restore(idle_after, store).await);
            let host = ForgeHost::new(GITHUB).unwrap();
            let rows = MemoryRows::silent();
            let github = MemoryFeed::silent(host.clone());
            let mounted = Arc::new(Mounted::default());
            let review = mounted
                .review
                .get_or_init(|| review_of(&rows, host, &github));
            tell(review, &polling);
            tokio::spawn(keep_up(Arc::clone(&polling), Arc::downgrade(&mounted)));
            Self {
                polling,
                rows,
                github,
                mounted,
            }
        }

        /// So many have HQ or the picker open.
        fn opened_by(&self, followers: usize) {
            FeatureServer::followers_changed(self.mounted.review.get().unwrap(), followers);
        }

        /// So many have the change of `branch` open.
        fn change_opened_by(&self, branch: &str, followers: usize) {
            let change = komrade_review_client::ChangeName {
                repository: "github.com/acme/widgets".parse().unwrap(),
                branch: branch.into(),
                unread: komrade_review_client::Unread::Pushed,
            };
            let review = self.mounted.review.get().unwrap();
            SubjectServer::followers_changed(review, &change, followers);
        }

        /// Whether it works, once every task did what there was to do.
        async fn works(&self) -> bool {
            tokio::time::sleep(Duration::from_millis(10)).await;
            assert_eq!(self.rows.is_working(), !self.polling.is_idle());
            self.rows.is_working()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_daemon_works_with_nothing_open_until_it_goes_idle_and_again_once_it_is_started() {
        let daemon = Daemon::start(|_| {}).await;
        assert!(daemon.works().await && daemon.github.is_working());

        tokio::time::sleep(IDLE_AFTER).await;
        assert!(!daemon.works().await && !daemon.github.is_working());

        daemon.polling.start();
        assert!(daemon.works().await && daemon.github.is_working());
    }

    #[tokio::test(start_paused = true)]
    async fn it_works_for_as_long_as_somebody_looks_and_goes_idle_a_while_after() {
        let daemon = Daemon::start(|_| {}).await;
        daemon.opened_by(1);
        tokio::time::sleep(IDLE_AFTER * 4).await;
        assert!(daemon.works().await);

        daemon.opened_by(0);
        tokio::time::sleep(IDLE_AFTER / 2).await;
        assert!(daemon.works().await);
        tokio::time::sleep(IDLE_AFTER / 2).await;
        assert!(!daemon.works().await);

        daemon.opened_by(1);
        assert!(daemon.works().await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_daemon_that_was_stopped_rests_over_a_restart_until_somebody_opens_a_client() {
        let daemon = Daemon::start(Polling::stop).await;
        assert!(!daemon.works().await);
        assert_eq!(daemon.github.rounds(), 0);

        daemon.opened_by(1);
        assert!(daemon.works().await);

        daemon.polling.stop();
        assert!(!daemon.works().await, "also while a client is open");
        daemon.opened_by(2);
        assert!(daemon.works().await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_daemon_that_was_stopped_is_active_again_once_another_change_is_opened() {
        let daemon = Daemon::start(|_| {}).await;
        daemon.opened_by(1);
        daemon.change_opened_by("feature/one", 1);
        assert!(daemon.works().await);

        daemon.polling.stop();
        assert!(!daemon.works().await, "it was open already");
        daemon.change_opened_by("feature/one", 0);
        assert!(!daemon.works().await);

        daemon.change_opened_by("feature/two", 1);
        assert!(daemon.works().await && daemon.github.is_working());
        assert!(!daemon.polling.is_idle(), "and says so");
    }

    #[tokio::test(start_paused = true)]
    async fn github_that_is_switched_off_is_not_asked_also_after_a_restart_and_at_once_when_on() {
        let daemon = Daemon::start(|polling| polling.set_github(false)).await;
        daemon.opened_by(1);
        assert!(daemon.works().await, "the worktrees are looked at");
        assert!(!daemon.github.is_working());
        assert_eq!(daemon.github.rounds(), 0);

        daemon.polling.set_github(true);
        assert!(daemon.works().await && daemon.github.is_working());
        assert_eq!(daemon.github.rounds(), 1);

        daemon.polling.set_github(false);
        assert!(daemon.works().await && !daemon.github.is_working());
    }

    #[tokio::test(start_paused = true)]
    async fn github_that_is_switched_on_is_asked_once_at_rest_and_wakes_nothing() {
        let stopped = Daemon::start(|polling| {
            polling.set_github(false);
            polling.stop();
        })
        .await;
        let idle = Daemon::start(|polling| polling.set_github(false)).await;
        tokio::time::sleep(IDLE_AFTER).await;

        for daemon in [stopped, idle] {
            assert!(!daemon.works().await);
            assert_eq!(daemon.github.rounds(), 0);

            daemon.polling.set_github(true);

            assert!(!daemon.works().await && !daemon.github.is_working());
            assert_eq!(daemon.github.rounds(), 1);
            tokio::time::sleep(IDLE_AFTER).await;
            assert_eq!(daemon.github.rounds(), 1);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn each_start_asks_the_forges_once_at_once_also_when_it_goes_idle_before_the_clock() {
        let daemon = Daemon::idle_after(ASK_FORGES_EVERY / 2, |_| {}).await;
        let after = async |time| {
            tokio::time::sleep(time).await;
            daemon.github.rounds()
        };
        let a_little = Duration::from_secs(1);
        assert_eq!(after(a_little).await, 1, "as the daemon starts");

        daemon.polling.start();
        assert_eq!(after(a_little).await, 2, "while it is active");
        assert_eq!(after(ASK_FORGES_EVERY * 2).await, 2, "idle by then");
        daemon.polling.start();
        assert_eq!(after(a_little).await, 3, "from idle");
        daemon.polling.stop();
        assert_eq!(after(a_little).await, 3);
        daemon.polling.start();
        assert_eq!(after(a_little).await, 4, "after a stop");
        daemon.opened_by(1);
        let looked = after(a_little).await;
        daemon.polling.start();
        assert_eq!(after(a_little).await, looked + 1, "while somebody looks");
    }

    #[tokio::test(start_paused = true)]
    async fn the_forges_are_asked_by_the_clock_only_after_it_was_started_and_while_nobody_looks() {
        let daemon = Daemon::start(|_| {}).await;
        let after = async |time| {
            tokio::time::sleep(time).await;
            daemon.github.rounds()
        };
        let a_little = Duration::from_secs(1);
        assert_eq!(after(a_little).await, 1, "as it starts");
        assert_eq!(after(IDLE_AFTER * 2).await, 1, "nobody asked for more");

        daemon.opened_by(1);
        let looked = after(a_little).await;
        assert_eq!(looked, 2, "somebody opened it");
        assert_eq!(after(ASK_FORGES_EVERY * 4).await, looked);
        daemon.opened_by(0);
        assert_eq!(after(IDLE_AFTER * 2).await, looked, "a look that ended");

        daemon.polling.start();
        let started = after(a_little).await;
        assert_eq!(after(ASK_FORGES_EVERY).await, started + 1);
        assert_eq!(after(ASK_FORGES_EVERY).await, started + 2);
        let when_idle = after(IDLE_AFTER).await;
        assert_eq!(after(IDLE_AFTER * 4).await, when_idle);
    }
}
