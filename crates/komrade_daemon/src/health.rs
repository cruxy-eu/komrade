//! How the daemon is doing, as the fleet says it on the control plane.

use std::sync::Arc;

use komrade_fleet::{Activity, DaemonHealth, Health, PollingChange};

use crate::polling::Polling;

/// The health of the daemon, from what it was told to poll. Asking for it does not keep the daemon active.
#[derive(Clone)]
pub struct PollingHealth {
    polling: Arc<Polling>,
}

impl PollingHealth {
    pub(crate) fn new(polling: Arc<Polling>) -> Self {
        Self { polling }
    }

    pub(crate) fn polling(&self) -> &Arc<Polling> {
        &self.polling
    }
}

fn health(polling: &Polling) -> Health {
    Health {
        activity: match polling.is_idle() {
            true => Activity::Idle,
            false => Activity::Active,
        },
        github_polling: polling.github(),
    }
}

impl DaemonHealth for PollingHealth {
    fn health(&self) -> Health {
        health(&self.polling)
    }

    async fn health_after(&self, seen: Health) -> Health {
        self.polling.once_other(seen, health).await
    }

    async fn change_polling(&self, change: PollingChange) -> Health {
        match change {
            PollingChange::Start => self.polling.start(),
            PollingChange::Stop => self.polling.stop(),
            PollingChange::EnableGithub => self.polling.set_github(true),
            PollingChange::DisableGithub => self.polling.set_github(false),
        }
        self.polling.kept().await;
        self.health()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use komrade_fleet::MemoryPollingStore;

    use super::*;

    const IDLE_AFTER: Duration = Duration::from_secs(60);

    async fn daemon() -> PollingHealth {
        let store = MemoryPollingStore::default();
        PollingHealth::new(Arc::new(Polling::restore(IDLE_AFTER, store).await))
    }

    /// What `wait` gives, which a test does not wait for without an end.
    async fn soon<T>(wait: impl Future<Output = T>) -> T {
        tokio::time::timeout(IDLE_AFTER * 10, wait)
            .await
            .expect("it comes in time")
    }

    const ACTIVE: Health = Health {
        activity: Activity::Active,
        github_polling: true,
    };

    const IDLE: Health = Health {
        activity: Activity::Idle,
        github_polling: true,
    };

    #[tokio::test(start_paused = true)]
    async fn whoever_waits_hears_that_the_daemon_went_idle_and_does_not_keep_it_active() {
        let daemon = daemon().await;
        tokio::time::advance(IDLE_AFTER / 2).await;
        assert_eq!(daemon.health(), ACTIVE);
        let waiting_since = tokio::time::Instant::now();

        assert_eq!(soon(daemon.health_after(ACTIVE)).await, IDLE);

        assert!(waiting_since.elapsed() <= IDLE_AFTER / 2 + Duration::from_millis(1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_start_while_somebody_waits_puts_off_that_the_daemon_goes_idle() {
        let daemon = daemon().await;
        let since = tokio::time::Instant::now();

        let (health, ()) = tokio::join!(soon(daemon.health_after(ACTIVE)), async {
            tokio::time::sleep(IDLE_AFTER / 2).await;
            daemon.polling.start();
        });

        assert_eq!(health, IDLE);
        assert!(since.elapsed() >= IDLE_AFTER + IDLE_AFTER / 2);
    }

    #[tokio::test(start_paused = true)]
    async fn each_change_of_the_polling_is_in_the_health_and_is_heard() {
        let daemon = daemon().await;

        for (change, before, after) in [
            (PollingChange::Stop, ACTIVE, IDLE),
            (PollingChange::Start, IDLE, ACTIVE),
            (
                PollingChange::DisableGithub,
                ACTIVE,
                Health {
                    github_polling: false,
                    ..ACTIVE
                },
            ),
            (
                PollingChange::EnableGithub,
                Health {
                    github_polling: false,
                    ..ACTIVE
                },
                ACTIVE,
            ),
        ] {
            let (heard, changed) = tokio::join!(soon(daemon.health_after(before)), async {
                daemon.change_polling(change).await
            });
            assert_eq!((heard, changed), (after, after), "{change:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_start_of_an_idle_daemon_is_heard() {
        let daemon = daemon().await;
        tokio::time::advance(IDLE_AFTER).await;

        let (heard, _) = tokio::join!(soon(daemon.health_after(IDLE)), async {
            daemon.polling.start()
        });

        assert_eq!(heard, ACTIVE);
    }

    #[tokio::test(start_paused = true)]
    async fn a_change_is_kept_before_it_is_answered_and_is_there_also_when_it_cannot_be() {
        let store = MemoryPollingStore::default();
        for store in [store.clone(), MemoryPollingStore::unavailable()] {
            let polling = Polling::restore(IDLE_AFTER, store).await;
            let daemon = PollingHealth::new(Arc::new(polling));
            assert_eq!(daemon.change_polling(PollingChange::Stop).await, IDLE);
        }

        let stopped = komrade_fleet::PollingChoice {
            stopped: true,
            github: true,
        };
        assert_eq!(store.kept(), Some(stopped));
    }

    /// A fleet in memory, whose daemon is a real one.
    struct Fleet {
        stores: komrade_fleet::MemoryFleetStores,
        dirs: komrade_fleet::MemoryProjectDirs,
        pairing: komrade_fleet::MemoryPairing,
        health: PollingHealth,
    }

    impl komrade_fleet_server::FleetContext for Fleet {
        type Stores = komrade_fleet::MemoryFleetStores;
        type Dirs = komrade_fleet::MemoryProjectDirs;
        type Pairing = komrade_fleet::MemoryPairing;
        type Health = PollingHealth;

        fn stores(&self) -> &komrade_fleet::MemoryFleetStores {
            &self.stores
        }

        fn dirs(&self) -> &komrade_fleet::MemoryProjectDirs {
            &self.dirs
        }

        fn pairing(&self) -> &komrade_fleet::MemoryPairing {
            &self.pairing
        }

        fn health(&self) -> &PollingHealth {
            &self.health
        }

        fn workspaces_root(&self) -> komrade_fleet::ProjectDir {
            komrade_fleet::ProjectDir::new("/srv/projects").unwrap()
        }

        fn this_machine(&self) -> komrade_kernel::MachineName {
            komrade_kernel::MachineName::new("laptop").unwrap()
        }

        fn me(&self) -> komrade_kernel::KomradeName {
            komrade_kernel::KomradeName::new("tom").unwrap()
        }
    }

    /// The menu bar item holds the stream open all day.
    #[tokio::test]
    async fn a_client_that_follows_the_health_neither_keeps_the_daemon_active_nor_starts_it_polling()
     {
        use komrade_control_api::StreamMessage;
        use komrade_control_client::{ControlClient, ControlClientConfiguration};
        use komrade_fleet_client::{Activity, FleetClient};

        const SOON: Duration = Duration::from_millis(300);
        let dir = tempfile::tempdir().unwrap();
        let store = MemoryPollingStore::default();
        let polling = Arc::new(Polling::restore(SOON, store.clone()).await);
        let fleet = Fleet {
            stores: komrade_fleet::MemoryFleetStores::new(),
            dirs: komrade_fleet::MemoryProjectDirs::default(),
            pairing: komrade_fleet::MemoryPairing::default(),
            health: PollingHealth::new(Arc::clone(&polling)),
        };
        let bus = komrade_events::MemoryBus::default();
        let control = crate::Control::default()
            .with_fleet(fleet, bus)
            .await
            .unwrap();
        let (router, _streams) = control.into_router();
        let socket = dir.path().join("daemon.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let client =
            FleetClient::new(ControlClient::new(ControlClientConfiguration::new(socket)).unwrap());

        // It is followed from before it goes idle, and its stream stays open.
        let mut held_open = client.follow_health().await.unwrap();
        let went_idle = async {
            loop {
                let health = match held_open.next().await.unwrap() {
                    StreamMessage::Snapshot(state) | StreamMessage::Resync(state) => state.state,
                    StreamMessage::Change(change) => change.change,
                };
                if health.activity == Activity::Idle {
                    return;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(10), went_idle)
            .await
            .expect("the daemon goes idle while its health is followed");

        // Another one that comes while it is idle does not wake it.
        let mut second = client.follow_health().await.unwrap();
        soon(second.next()).await.unwrap();
        assert!(polling.is_idle());
        polling.kept().await;
        assert_eq!(
            store.kept(),
            None,
            "following the health changed what is polled"
        );
    }
}
