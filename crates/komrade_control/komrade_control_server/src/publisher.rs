//! How a feature hands its changes to the server: it publishes each under its revision, and every follower gets it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use komrade_control_api::Revision;
use tokio::sync::Notify;

use crate::StreamBacklog;
use crate::backlog::{Backlog, Next};

/// Where a feature publishes the changes of its live state, for every follower of its stream.
///
/// The feature holds one, and the server follows it, through [`FeatureServer::publisher`](crate::FeatureServer::publisher).
/// The feature publishes every change under the next revision, after the change is in the state that its
/// [snapshot](crate::FeatureServer::snapshot) gives, and in the order of the revisions.
/// Publishing never waits: a follower that falls behind its backlog gets a resync instead of what it missed.
///
/// A clone publishes to the same followers.
pub struct Publisher<C> {
    followers: Arc<Mutex<Vec<Weak<Follower<C>>>>>,
}

/// The changes that one follower has yet to get, and the signal that one came.
struct Follower<C> {
    backlog: Mutex<Backlog<Arc<C>>>,
    arrived: Notify,
}

impl<C> Publisher<C> {
    /// A publisher that nobody follows yet.
    pub fn new() -> Self {
        Self {
            followers: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Hands `change`, which left `revision`, to every follower.
    pub fn publish(&self, revision: Revision, change: C) {
        let change = Arc::new(change);
        locked(&self.followers).retain(|follower| {
            let Some(follower) = follower.upgrade() else {
                return false;
            };
            locked(&follower.backlog).push(revision, Arc::clone(&change));
            follower.arrived.notify_one();
            true
        });
    }

    /// A new follower, which gets every change from now on, as many as `backlog` holds.
    pub(crate) fn follow(&self, backlog: StreamBacklog) -> Following<C> {
        let follower = Arc::new(Follower {
            backlog: Mutex::new(Backlog::new(backlog)),
            arrived: Notify::new(),
        });
        locked(&self.followers).push(Arc::downgrade(&follower));
        Following { follower }
    }
}

impl<C> Default for Publisher<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C> Clone for Publisher<C> {
    fn clone(&self) -> Self {
        Self {
            followers: Arc::clone(&self.followers),
        }
    }
}

/// One follower of a publisher. It follows until it is dropped.
pub(crate) struct Following<C> {
    follower: Arc<Follower<C>>,
}

impl<C> Following<C> {
    /// What the follower gets next. Waits until there is something.
    pub(crate) async fn next(&self) -> Next<Arc<C>> {
        loop {
            if let Some(next) = locked(&self.follower.backlog).next() {
                return next;
            }
            self.follower.arrived.notified().await;
        }
    }

    /// The follower got the whole state at `revision`.
    pub(crate) fn synced(&self, revision: Revision) {
        locked(&self.follower.backlog).synced(revision);
    }
}

/// What a mutex holds. A task that panicked while it held it left nothing half done: every change is one step.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACKLOG: StreamBacklog = StreamBacklog::DEFAULT;

    #[tokio::test]
    async fn every_follower_gets_every_change() {
        let publisher = Publisher::new();
        let first = publisher.follow(BACKLOG);
        let second = publisher.follow(BACKLOG);

        publisher.publish(Revision::new(1), "first");

        for follower in [first, second] {
            assert_eq!(
                follower.next().await,
                Next::Change(Revision::new(1), Arc::new("first"))
            );
        }
    }

    #[tokio::test]
    async fn a_follower_that_is_gone_gets_nothing_any_more() {
        let publisher = Publisher::new();
        drop(publisher.follow(BACKLOG));

        publisher.publish(Revision::new(1), "first");

        assert!(locked(&publisher.followers).is_empty());
    }
}
