//! The health of the daemon as a subject of the fleet, and the changes of what it polls.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use komrade_control_api::{Actor, Revision, RunId, Snapshot};
use komrade_control_server::{MayFollow, SubjectPublisher, SubjectServer, SubjectSnapshotResult};
use komrade_fleet::{DaemonHealth, Health};
use komrade_fleet_api::{self as api, Daemon, ThisDaemon};

use crate::{FleetContext, wire};

/// The streams of the health of the daemon: what the control server mounts next to the fleet.
///
/// It does not wait for the fleet directory, so a daemon whose directory cannot be read says how it is doing too.
#[derive(Clone)]
pub struct HealthServer {
    last: Arc<Mutex<Last>>,
    publisher: SubjectPublisher<Daemon>,
    run: RunId,
}

/// The health as it was last published.
struct Last {
    health: Health,
    revision: Revision,
}

impl HealthServer {
    /// Starts the task that publishes each other health of the daemon of `context`.
    pub(crate) fn start<C: FleetContext>(context: Arc<C>, run: RunId) -> Self {
        let server = Self {
            last: Arc::new(Mutex::new(Last {
                health: context.health().health(),
                revision: Revision::INITIAL,
            })),
            publisher: SubjectPublisher::new(),
            run,
        };
        let publishing = server.clone();
        tokio::spawn(async move {
            let _closing = publishing.publisher.close_on_drop();
            loop {
                let seen = publishing.last().health;
                let health = context.health().health_after(seen).await;
                publishing.publish(health);
            }
        });
        server
    }

    fn publish(&self, health: Health) {
        let mut last = self.last();
        last.health = health;
        last.revision = last.revision.next();
        self.publisher
            .publish(&ThisDaemon {}, last.revision, wire::health(health));
    }

    fn last(&self) -> MutexGuard<'_, Last> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SubjectServer for HealthServer {
    type Subject = Daemon;

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self, _: &ThisDaemon) -> SubjectSnapshotResult<api::Health> {
        let last = self.last();
        Ok(Snapshot {
            run: self.run,
            revision: last.revision,
            state: wire::health(last.health),
        })
    }

    fn publisher(&self) -> &SubjectPublisher<Daemon> {
        &self.publisher
    }

    /// Whoever follows the health does not make the daemon active.
    fn followers_changed(&self, _: &ThisDaemon, _: usize) {}
}
