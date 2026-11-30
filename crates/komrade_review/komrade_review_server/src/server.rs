//! The one task that owns review, and the handle through which the control server and the daemon reach it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use komrade_control_api::{Revision, RunId, Snapshot};
use komrade_control_server::{FeatureServer, Publisher, Reply, SnapshotError};
use komrade_kernel::Repository;
use komrade_review::{
    Answer, Checkout, Input, LocalChanges, Output, PullRequestFeed, Request, RequestId, Review,
    ReviewConfig, ReviewEvent,
};
use komrade_review_api::{self as api, Inbox, InboxChange, Refresh, ReviewOperation};
use tokio::sync::{mpsc, oneshot};

use crate::ReviewContext;
use crate::wire;

/// Review inside a daemon: the handle of the task that owns it.
///
/// It is what the control server mounts, and what the daemon hands the inputs that its events become.
/// A clone reaches the same task.
#[derive(Clone)]
pub struct ReviewServer {
    messages: mpsc::UnboundedSender<Message>,
    live: Arc<Live>,
}

/// What review tells without being asked, in the order in which it happened.
///
/// The daemon takes every event and puts it on its bus; events that nobody takes wait here.
pub struct ReviewEvents {
    events: mpsc::UnboundedReceiver<ReviewEvent>,
}

impl ReviewEvents {
    /// The next event. Waits until there is one, and is `None` once review is gone.
    pub async fn next(&mut self) -> Option<ReviewEvent> {
        self.events.recv().await
    }
}

/// What the task of review takes, one at a time.
enum Message {
    Input(Input),
    Request(Request, oneshot::Sender<Reply>),
}

/// The live state of review as it travels, under its revision, and where its changes are published.
struct Live {
    snapshot: Mutex<Snapshot<Inbox>>,
    publisher: Publisher<InboxChange>,
}

impl ReviewServer {
    /// Starts the task that owns review over `context`, on the runtime that the caller runs on,
    /// with the forges of the context and nobody following, so every feed rests.
    ///
    /// The snapshots of its live state name `run`, the run of the daemon.
    /// Its events come out of the [`ReviewEvents`] it returns.
    pub fn start<C: ReviewContext>(context: C, run: RunId) -> (Self, ReviewEvents) {
        let review = Review::new(ReviewConfig::new(context.forges().keys()));
        let context = Arc::new(context);
        let (messages, inbox) = mpsc::unbounded_channel();
        let (emitted, events) = mpsc::unbounded_channel();
        let live = Arc::new(Live {
            snapshot: Mutex::new(Snapshot {
                run,
                revision: Revision::INITIAL,
                state: Inbox::default(),
            }),
            publisher: Publisher::new(),
        });

        tokio::spawn(follow_local_changes(Arc::clone(&context), messages.clone()));
        for host in context.forges().keys() {
            tokio::spawn(follow_forge(
                Arc::clone(&context),
                host.clone(),
                messages.clone(),
            ));
        }
        let task = Task {
            context,
            review,
            live: Arc::clone(&live),
            emitted,
            pending: BTreeMap::new(),
            next_request: 0,
        };
        tokio::spawn(task.run(inbox));
        (Self { messages, live }, ReviewEvents { events })
    }

    /// The fleet's checkouts changed, and these are all of them now.
    pub fn checkouts_changed(&self, checkouts: Vec<Checkout>) {
        self.send(Input::CheckoutsChanged(checkouts));
    }

    fn send(&self, input: Input) {
        // The task runs while a handle lives, so the channel is open.
        let _ = self.messages.send(Message::Input(input));
    }
}

impl FeatureServer for ReviewServer {
    type Feature = api::Review;

    async fn carry_out(&self, operation: ReviewOperation) -> Reply {
        let request = match operation {
            ReviewOperation::Refresh(Refresh { repository }) => Request::Refresh { repository },
        };
        let (answer, answered) = oneshot::channel();
        if self
            .messages
            .send(Message::Request(request, answer))
            .is_err()
        {
            return Reply::unavailable();
        }
        answered.await.unwrap_or_else(|_| Reply::unavailable())
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<Inbox>, SnapshotError> {
        Ok(locked(&self.live.snapshot).clone())
    }

    fn publisher(&self) -> &Publisher<InboxChange> {
        &self.live.publisher
    }

    fn followers_changed(&self, followers: usize) {
        self.send(Input::FollowersChanged {
            followers: u32::try_from(followers).unwrap_or(u32::MAX),
        });
    }
}

/// The task that owns review: it hands review one input at a time, and carries out what review returns.
struct Task<C> {
    context: Arc<C>,
    review: Review,
    live: Arc<Live>,
    emitted: mpsc::UnboundedSender<ReviewEvent>,
    pending: BTreeMap<RequestId, oneshot::Sender<Reply>>,
    next_request: u64,
}

impl<C: ReviewContext> Task<C> {
    async fn run(mut self, mut messages: mpsc::UnboundedReceiver<Message>) {
        while let Some(message) = messages.recv().await {
            let input = match message {
                Message::Input(input) => input,
                Message::Request(request, answer) => {
                    let id = RequestId::new(self.next_request);
                    self.next_request += 1;
                    self.pending.insert(id, answer);
                    Input::Requested { id, request }
                }
            };
            for output in self.review.handle(input, chrono::Utc::now()) {
                self.carry_out(output).await;
            }
        }
    }

    async fn carry_out(&mut self, output: Output) {
        let context = &*self.context;
        match output {
            Output::WatchCheckouts(checkouts) => context.local_changes().watch(checkouts).await,
            Output::Watch(watched) => {
                for (host, forge) in context.forges() {
                    let there: BTreeSet<Repository> = watched
                        .iter()
                        .filter(|repository| repository.host() == host)
                        .cloned()
                        .collect();
                    forge.follow(there).await;
                }
            }
            Output::AskNow(repository) => {
                if let Some(forge) = context.forges().get(repository.host()) {
                    forge.ask_now(repository).await;
                }
            }
            Output::FeedsWork => {
                for forge in context.forges().values() {
                    forge.work().await;
                }
            }
            Output::FeedsRest => {
                for forge in context.forges().values() {
                    forge.rest().await;
                }
            }
            Output::Publish(inbox) => self.publish(wire::inbox(&inbox)),
            Output::Emit(event) => {
                let _ = self.emitted.send(event);
            }
            Output::Answer { id, answer } => {
                if let Some(pending) = self.pending.remove(&id) {
                    // A client that went away takes no answer.
                    let _ = pending.send(reply(answer));
                }
            }
        }
    }

    /// Takes in the inbox as it is now, and publishes each repository whose part changed under the next revision.
    ///
    /// The state moves to the last revision before the first change is published,
    /// so a follower that takes a snapshot in between drops the changes it holds already.
    fn publish(&self, next: Inbox) {
        let (first, changes) = {
            let mut snapshot = locked(&self.live.snapshot);
            let changes = snapshot.state.changes_to(&next);
            let first = snapshot.revision;
            let count = u64::try_from(changes.len()).unwrap_or(u64::MAX);
            snapshot.revision = Revision::new(first.number() + count);
            snapshot.state = next;
            (first, changes)
        };
        let mut revision = first;
        for change in changes {
            revision = revision.next();
            self.live.publisher.publish(revision, change);
        }
    }
}

fn reply(answer: Answer) -> Reply {
    match answer {
        Answer::Refreshed(refreshed) => {
            Reply::of::<Refresh>(refreshed.map_err(wire::refresh_error))
        }
    }
}

/// Hands review every state that git's side reads, and every failure, until review is gone.
async fn follow_local_changes<C: ReviewContext>(
    context: Arc<C>,
    messages: mpsc::UnboundedSender<Message>,
) {
    loop {
        let input = match context.local_changes().next().await {
            Ok(change) => Input::LocalChangesChanged(change),
            Err(error) => {
                tracing::warn!(error = ?error, "git's side could not read a checkout");
                Input::LocalChangesFailed((*error).clone())
            }
        };
        if messages.send(Message::Input(input)).is_err() {
            return;
        }
    }
}

/// Hands review every delivery of the forge of `host`, and every failure, until review is gone.
async fn follow_forge<C: ReviewContext>(
    context: Arc<C>,
    host: String,
    messages: mpsc::UnboundedSender<Message>,
) {
    let Some(forge) = context.forges().get(&host) else {
        return;
    };
    loop {
        let input = match forge.next().await {
            Ok(delivery) => Input::Delivered(delivery),
            Err(error) => {
                tracing::warn!(%host, error = ?error, "a forge could not be asked");
                Input::FeedFailed((*error).clone())
            }
        };
        if messages.send(Message::Input(input)).is_err() {
            return;
        }
    }
}

/// What a mutex holds. Every change under it is one step, so a panic leaves nothing half done.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_operation_to_review_whose_task_is_gone_is_answered_as_unavailable() {
        let (messages, task) = mpsc::unbounded_channel();
        drop(task);
        let review = ReviewServer {
            messages,
            live: Arc::new(Live {
                snapshot: Mutex::new(Snapshot {
                    run: RunId::from_random_bits(1),
                    revision: Revision::INITIAL,
                    state: Inbox::default(),
                }),
                publisher: Publisher::new(),
            }),
        };

        let reply = review
            .carry_out(ReviewOperation::Refresh(Refresh::default()))
            .await;

        assert_eq!(reply, Reply::unavailable());
    }
}
