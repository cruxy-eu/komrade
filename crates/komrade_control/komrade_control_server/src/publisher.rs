//! How a feature hands its changes to the server: it publishes each under its revision, and every follower gets it.
//! The changes of a subject go to the followers of that subject alone.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use komrade_control_api::{Revision, Subject};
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
/// A feature that does not run any more [closes](Self::close) it: what its followers have would grow stale unseen.
///
/// A clone publishes to the same followers.
pub struct Publisher<C> {
    channel: Arc<Mutex<Channel<Followers<C>>>>,
}

/// Who follows a publisher, and whether it is closed, which it is for good.
struct Channel<F> {
    followers: F,
    is_closed: bool,
}

impl<F: Default> Default for Channel<F> {
    fn default() -> Self {
        Self {
            followers: F::default(),
            is_closed: false,
        }
    }
}

/// The changes that one follower has yet to get, and the signal that one came.
struct Follower<C> {
    backlog: Mutex<Backlog<Arc<C>>>,
    arrived: Notify,
}

impl<C> Follower<C> {
    fn close(&self) {
        locked(&self.backlog).close();
        self.arrived.notify_one();
    }
}

impl<C> Publisher<C> {
    /// A publisher that nobody follows yet.
    pub fn new() -> Self {
        Self {
            channel: Arc::default(),
        }
    }

    /// Hands `change`, which left `revision`, to every follower.
    pub fn publish(&self, revision: Revision, change: C) {
        hand_over(&mut locked(&self.channel).followers, revision, change);
    }

    /// The feature does not run any more: the stream of each follower ends, and so does that of each who comes later.
    /// Every operation is answered with `503 Service Unavailable` from now on, but for those that the feature
    /// [carries out all the same](crate::FeatureServer::carry_out_closed).
    pub fn close(&self) {
        let mut channel = locked(&self.channel);
        channel.is_closed = true;
        close_all(std::mem::take(&mut channel.followers));
    }

    pub(crate) fn is_closed(&self) -> bool {
        locked(&self.channel).is_closed
    }

    /// A new follower, which gets every change from now on, as many as `backlog` holds.
    pub(crate) fn follow(&self, backlog: StreamBacklog) -> Following<C> {
        let following = Following::new(backlog);
        let mut channel = locked(&self.channel);
        if channel.is_closed {
            following.follower.close();
        } else {
            channel.followers.push(Arc::downgrade(&following.follower));
        }
        following
    }
}

impl<C: Send + Sync + 'static> Publisher<C> {
    /// What closes the publisher once it is dropped. The task that owns the feature holds it while it runs, so that
    /// the publisher closes however the task ends.
    #[must_use = "it closes the publisher when it is dropped"]
    pub fn close_on_drop(&self) -> Closing {
        let publisher = self.clone();
        Closing::new(ClosesOn::Drop, move || publisher.close())
    }

    /// What closes the publisher when it is dropped by a panic, for a task that may end while the feature goes on.
    #[must_use = "it closes the publisher when a panic drops it"]
    pub fn close_on_panic(&self) -> Closing {
        let publisher = self.clone();
        Closing::new(ClosesOn::Panic, move || publisher.close())
    }
}

/// Closes a publisher when it is dropped, or when a panic drops it.
///
/// A release build aborts at a panic (`panic = "abort"`), which ends the whole daemon and every stream with it: there it
/// closes only for a task that ends without one.
pub struct Closing {
    on: ClosesOn,
    close: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClosesOn {
    Drop,
    Panic,
}

impl Closing {
    fn new(on: ClosesOn, close: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            on,
            close: Box::new(close),
        }
    }
}

impl Drop for Closing {
    fn drop(&mut self) {
        if self.on == ClosesOn::Drop || std::thread::panicking() {
            (self.close)();
        }
    }
}

/// Says to each of `followers` that nothing comes any more.
fn close_all<C>(followers: Followers<C>) {
    for follower in followers.iter().filter_map(Weak::upgrade) {
        follower.close();
    }
}

/// Hands `change` to each of `followers` that is still there, and lets go of the ones that are gone.
fn hand_over<C>(followers: &mut Vec<Weak<Follower<C>>>, revision: Revision, change: C) {
    let change = Arc::new(change);
    followers.retain(|follower| {
        let Some(follower) = follower.upgrade() else {
            return false;
        };
        locked(&follower.backlog).push(revision, Arc::clone(&change));
        follower.arrived.notify_one();
        true
    });
}

impl<C> Default for Publisher<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C> Clone for Publisher<C> {
    fn clone(&self) -> Self {
        Self {
            channel: Arc::clone(&self.channel),
        }
    }
}

/// Where a feature publishes the changes of the live state of each [subject](Subject) of one kind.
///
/// The feature holds one for each kind of subject it serves, and the server follows it, through
/// [`SubjectServer::publisher`](crate::SubjectServer::publisher).
/// A change goes to the followers of the subject it is about, and to nobody else: a subject that nobody follows
/// costs nothing to publish to.
/// The feature publishes every change of a subject under the next revision of that subject, after the change is in
/// the state that its [snapshot](crate::SubjectServer::snapshot) gives, and in the order of the revisions.
/// Publishing never waits.
/// A feature that does not run any more [closes](Self::close) it, next to its [`Publisher`].
///
/// A clone publishes to the same followers.
pub struct SubjectPublisher<S: Subject> {
    channel: Arc<Mutex<Channel<Subjects<S>>>>,
}

/// The followers of each subject that has any.
type Subjects<S> = BTreeMap<<S as Subject>::Name, Followers<<S as Subject>::Change>>;

/// The followers of one subject.
type Followers<C> = Vec<Weak<Follower<C>>>;

impl<S: Subject> SubjectPublisher<S> {
    /// A publisher that nobody follows yet.
    pub fn new() -> Self {
        Self {
            channel: Arc::default(),
        }
    }

    /// Hands `change`, which left `revision` of `subject`, to every follower of that subject.
    pub fn publish(&self, subject: &S::Name, revision: Revision, change: S::Change) {
        let subjects = &mut locked(&self.channel).followers;
        let Some(followers) = subjects.get_mut(subject) else {
            return;
        };
        hand_over(followers, revision, change);
        if followers.is_empty() {
            subjects.remove(subject);
        }
    }

    /// The feature does not run any more: the stream of each follower of each subject ends, and so does that of each
    /// who comes later.
    pub fn close(&self) {
        let mut channel = locked(&self.channel);
        channel.is_closed = true;
        for followers in std::mem::take(&mut channel.followers).into_values() {
            close_all(followers);
        }
    }

    /// What closes the publisher once it is dropped: see [`Publisher::close_on_drop`].
    #[must_use = "it closes the publisher when it is dropped"]
    pub fn close_on_drop(&self) -> Closing {
        let publisher = self.clone();
        Closing::new(ClosesOn::Drop, move || publisher.close())
    }

    /// What closes the publisher when it is dropped by a panic: see [`Publisher::close_on_panic`].
    #[must_use = "it closes the publisher when a panic drops it"]
    pub fn close_on_panic(&self) -> Closing {
        let publisher = self.clone();
        Closing::new(ClosesOn::Panic, move || publisher.close())
    }

    /// A new follower of `subject`, which gets every change of it from now on, as many as `backlog` holds.
    pub(crate) fn follow(&self, subject: &S::Name, backlog: StreamBacklog) -> Following<S::Change> {
        let following = Following::new(backlog);
        let mut channel = locked(&self.channel);
        if channel.is_closed {
            following.follower.close();
            return following;
        }
        let subjects = &mut channel.followers;
        // A subject that nobody follows any more is never published to again, so this is where it goes.
        subjects.retain(|_, followers| {
            followers.retain(|follower| follower.strong_count() > 0);
            !followers.is_empty()
        });
        subjects
            .entry(subject.clone())
            .or_default()
            .push(Arc::downgrade(&following.follower));
        following
    }
}

impl<S: Subject> Default for SubjectPublisher<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: Subject> Clone for SubjectPublisher<S> {
    fn clone(&self) -> Self {
        Self {
            channel: Arc::clone(&self.channel),
        }
    }
}

/// One follower of a publisher. It follows until it is dropped.
pub(crate) struct Following<C> {
    follower: Arc<Follower<C>>,
}

impl<C> Following<C> {
    fn new(backlog: StreamBacklog) -> Self {
        Self {
            follower: Arc::new(Follower {
                backlog: Mutex::new(Backlog::new(backlog)),
                arrived: Notify::new(),
            }),
        }
    }

    /// What the follower gets next. Waits until there is something.
    pub(crate) async fn next(&self) -> Next<Arc<C>> {
        loop {
            if let Some(next) = locked(&self.follower.backlog).next() {
                return next;
            }
            self.follower.arrived.notified().await;
        }
    }

    /// Whether nothing comes any more, because the feature does not run.
    pub(crate) fn is_closed(&self) -> bool {
        locked(&self.follower.backlog).is_closed()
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

        assert!(locked(&publisher.channel).followers.is_empty());
    }

    #[tokio::test]
    async fn whoever_follows_a_closed_publisher_gets_nothing_any_more_whenever_it_came() {
        let publisher = Publisher::new();
        let before = publisher.follow(BACKLOG);
        publisher.publish(Revision::new(1), "first");

        publisher.close();
        let after = publisher.follow(BACKLOG);

        assert_eq!(before.next().await, Next::Closed);
        assert_eq!(after.next().await, Next::Closed);
    }

    #[tokio::test]
    async fn a_publisher_closes_as_the_task_that_holds_it_ends() {
        #[derive(Clone, Copy)]
        enum Ends {
            Panicking,
            Returning,
        }
        let is_closed_after = |on: fn(&Publisher<()>) -> Closing, ends| async move {
            let publisher = Publisher::new();
            let closing = on(&publisher);
            let task = tokio::spawn(async move {
                let _closing = closing;
                tokio::task::yield_now().await;
                match ends {
                    Ends::Panicking => panic!("a task of the test panics"),
                    Ends::Returning => {}
                }
            });
            // The error is the panic of the test's own.
            let _ = task.await;
            publisher.is_closed()
        };

        assert!(is_closed_after(Publisher::close_on_drop, Ends::Returning).await);
        assert!(is_closed_after(Publisher::close_on_drop, Ends::Panicking).await);
        assert!(!is_closed_after(Publisher::close_on_panic, Ends::Returning).await);
        assert!(is_closed_after(Publisher::close_on_panic, Ends::Panicking).await);
    }

    /// A subject of the tests: a counter by its name.
    struct Counter;

    struct Counters;

    impl komrade_control_api::Feature for Counters {
        const NAME: &'static str = "counters";
        type Operation = NoOperation;
        type State = ();
        type Change = ();
    }

    #[derive(serde::Deserialize)]
    enum NoOperation {}

    impl komrade_control_api::AnyOperation for NoOperation {
        const NAMES: &'static [&'static str] = &[];
    }

    impl Subject for Counter {
        type Feature = Counters;
        const KIND: &'static str = "counter";
        type Name = String;
        type State = u64;
        type Change = u64;
    }

    #[tokio::test]
    async fn a_change_of_a_subject_goes_to_the_followers_of_that_subject_alone() {
        let publisher = SubjectPublisher::<Counter>::new();
        let (first, second) = ("first".to_owned(), "second".to_owned());
        let of_first = publisher.follow(&first, BACKLOG);
        let of_second = publisher.follow(&second, BACKLOG);

        publisher.publish(&second, Revision::new(1), 7);
        publisher.publish(&first, Revision::new(1), 3);

        assert_eq!(
            of_first.next().await,
            Next::Change(Revision::new(1), Arc::new(3))
        );
        assert_eq!(
            of_second.next().await,
            Next::Change(Revision::new(1), Arc::new(7))
        );
        assert!(locked(&of_first.follower.backlog).next().is_none());
    }

    #[tokio::test]
    async fn a_subject_that_nobody_follows_any_more_is_let_go() {
        let publisher = SubjectPublisher::<Counter>::new();
        let (first, second) = ("first".to_owned(), "second".to_owned());
        drop(publisher.follow(&first, BACKLOG));
        drop(publisher.follow(&second, BACKLOG));

        publisher.publish(&first, Revision::new(1), 3);
        assert_eq!(
            locked(&publisher.channel)
                .followers
                .keys()
                .collect::<Vec<_>>(),
            [&second]
        );

        let _third = publisher.follow(&"third".to_owned(), BACKLOG);
        assert_eq!(
            locked(&publisher.channel)
                .followers
                .keys()
                .collect::<Vec<_>>(),
            [&"third".to_owned()]
        );
    }
}
