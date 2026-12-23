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

        assert_eq!(daemon.health_after(ACTIVE).await, IDLE);

        assert!(waiting_since.elapsed() <= IDLE_AFTER / 2 + Duration::from_millis(1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_while_somebody_waits_puts_off_that_the_daemon_goes_idle() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = daemon(&dir);
        let since = tokio::time::Instant::now();

        let (health, ()) = tokio::join!(daemon.health_after(ACTIVE), async {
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
            let (heard, changed) = tokio::join!(daemon.health_after(before), async {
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

        let (heard, _) = tokio::join!(daemon.health_after(IDLE), async { daemon.polling.read() });

        assert_eq!(heard, ACTIVE);
    }
}
