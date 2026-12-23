//! How the daemon is doing, as the fleet says it on the control plane.

use std::sync::Arc;

use komrade_fleet::{Activity, DaemonHealth, Health, PollingChange};

use crate::polling::Polling;

/// The health of the daemon, from what it polls and when its overview was last read.
/// Asking for it reads no overview, so it does not keep the daemon active.
pub struct PollingHealth {
    polling: Arc<Polling>,
}

impl PollingHealth {
    pub(crate) fn new(polling: Arc<Polling>) -> Self {
        Self { polling }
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

    fn change_polling(&self, change: PollingChange) -> Health {
        match change {
            PollingChange::Start => {
                self.polling.read();
            }
            PollingChange::Stop => self.polling.stop(),
            PollingChange::EnableGithub => self.polling.set_github(true),
            PollingChange::DisableGithub => self.polling.set_github(false),
        }
        self.health()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const IDLE_AFTER: Duration = Duration::from_secs(60);

    fn daemon(dir: &tempfile::TempDir) -> PollingHealth {
        let file = dir.path().join("polling.toml");
        PollingHealth::new(Arc::new(Polling::restore(IDLE_AFTER, file)))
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
        let dir = tempfile::tempdir().unwrap();
        let daemon = daemon(&dir);
        tokio::time::advance(IDLE_AFTER / 2).await;
        assert_eq!(daemon.health(), ACTIVE);
        let waiting_since = tokio::time::Instant::now();

        assert_eq!(soon(daemon.health_after(ACTIVE)).await, IDLE);

        assert!(waiting_since.elapsed() <= IDLE_AFTER / 2 + Duration::from_millis(1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_while_somebody_waits_puts_off_that_the_daemon_goes_idle() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = daemon(&dir);
        let since = tokio::time::Instant::now();

        let (health, ()) = tokio::join!(soon(daemon.health_after(ACTIVE)), async {
            tokio::time::sleep(IDLE_AFTER / 2).await;
            daemon.polling.read();
        });

        assert_eq!(health, IDLE);
        assert!(since.elapsed() >= IDLE_AFTER + IDLE_AFTER / 2);
    }

    #[tokio::test(start_paused = true)]
    async fn each_change_of_the_polling_is_in_the_health_and_is_heard() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = daemon(&dir);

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
                daemon.change_polling(change)
            });
            assert_eq!((heard, changed), (after, after), "{change:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_of_an_idle_daemon_is_heard() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = daemon(&dir);
        tokio::time::advance(IDLE_AFTER).await;

        let (heard, _) = tokio::join!(soon(daemon.health_after(IDLE)), async {
            daemon.polling.read()
        });

        assert_eq!(heard, ACTIVE);
    }

    /// A fleet in memory, whose daemon is a real one.
    struct Fleet {
        stores: komrade_fleet::MemoryFleetStores,
        dirs: komrade_fleet::MemoryFactoryDirs,
        pairing: komrade_fleet::MemoryPairing,
        health: PollingHealth,
    }

    impl komrade_fleet_server::FleetContext for Fleet {
        type Stores = komrade_fleet::MemoryFleetStores;
        type Dirs = komrade_fleet::MemoryFactoryDirs;
        type Pairing = komrade_fleet::MemoryPairing;
        type Health = PollingHealth;

        fn stores(&self) -> &komrade_fleet::MemoryFleetStores {
            &self.stores
        }

        fn dirs(&self) -> &komrade_fleet::MemoryFactoryDirs {
            &self.dirs
        }

        fn pairing(&self) -> &komrade_fleet::MemoryPairing {
            &self.pairing
        }

        fn health(&self) -> &PollingHealth {
            &self.health
        }

        fn workspaces_root(&self) -> komrade_fleet::FactoryDir {
            komrade_fleet::FactoryDir::new("/srv/factories").unwrap()
        }

        fn this_machine(&self) -> komrade_kernel::MachineName {
            komrade_kernel::MachineName::new("laptop").unwrap()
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
        let file = dir.path().join("polling.toml");
        let polling = Arc::new(Polling::restore(SOON, file.clone()));
        let fleet = Fleet {
            stores: komrade_fleet::MemoryFleetStores::new(),
            dirs: komrade_fleet::MemoryFactoryDirs::default(),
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

        // Another one that comes while it is idle does not wake it, nor does what waits to poll.
        let mut second = client.follow_health().await.unwrap();
        soon(second.next()).await.unwrap();
        let polls = tokio::time::timeout(SOON, polling.wait_until_active()).await;
        assert!(polls.is_err(), "following the health started the polling");
        assert!(polling.is_idle());
        assert!(
            !file.exists(),
            "following the health changed what is polled"
        );
    }
}
