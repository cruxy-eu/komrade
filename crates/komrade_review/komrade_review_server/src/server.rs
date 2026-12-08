//! The one task that owns review and the inbox, and the handle through which the control server and the daemon
//! reach it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use exn::OptionExt;
use komrade_control_api::{Revision, RunId, Snapshot};
use komrade_control_server::{
    FeatureServer, Publisher, Reply, SnapshotError, SubjectPublisher, SubjectServer,
    SubjectSnapshotError,
};
use komrade_review::{
    Answer, ChangeId, Clones, FetchError, ForgeHost, HeadToFetch, Input, KnownPullRequestsStore,
    Output, PullRequestFeed, Request, RequestId, Review, ReviewConfig, ReviewEvent, ReviewStores,
    SourceId,
};
use komrade_review_api::{
    self as api, ChangeContent, ChangeName, Inbox, InboxChange, Refresh, ReviewOperation,
};
use komrade_review_inbox::{InboxProjection, RowSource, RowsStated};
use tokio::sync::{mpsc, oneshot};

use crate::ReviewContext;
use crate::wire;

/// Review inside a daemon: the handle of the task that owns it.
///
/// It is what the control server mounts, as the feature and as its subjects, the changes.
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
    /// What a source of rows states: review is handed its branches, and then the inbox its rows.
    Stated(SourceId, RowsStated),
    Request(Request, oneshot::Sender<Reply>),
    /// What one change is now, for a follower that starts. `None` is the answer for a change that review does not
    /// know.
    ChangeSnapshot(ChangeId, oneshot::Sender<Option<Snapshot<ChangeContent>>>),
}

/// The live state of review as it travels, under its revision, and where its changes are published.
struct Live {
    snapshot: Mutex<Snapshot<Inbox>>,
    publisher: Publisher<InboxChange>,
    /// Where what became of each followed change is published.
    changes: SubjectPublisher<api::Change>,
}

impl ReviewServer {
    /// Starts the task that owns review over `context`, on the runtime that the caller runs on,
    /// with the sources of the context and nobody following, so every feed rests.
    ///
    /// The task first loads what the stores of the context kept of each forge, and takes nothing else before
    /// review has it: the inbox starts from what the forges last said, as of the moment they said it.
    ///
    /// The snapshots of its live state name `run`, the run of the daemon.
    /// Its events come out of the [`ReviewEvents`] it returns.
    pub fn start<C: ReviewContext>(context: C, run: RunId) -> (Self, ReviewEvents) {
        let review = Review::new(ReviewConfig::new(
            context
                .forges()
                .iter()
                .map(|(host, forge)| (host.clone(), forge.title.clone())),
        ));
        let shown = InboxProjection::new(
            context
                .row_sources()
                .iter()
                .map(|(id, rows)| (id.clone(), rows.title.clone())),
            review.changes(),
        );
        let context = Arc::new(context);
        let (messages, inbox) = mpsc::unbounded_channel();
        let (emitted, events) = mpsc::unbounded_channel();
        let live = Arc::new(Live {
            snapshot: Mutex::new(Snapshot {
                run,
                revision: Revision::INITIAL,
                state: wire::inbox(shown.inbox()),
            }),
            publisher: Publisher::new(),
            changes: SubjectPublisher::new(),
        });

        for source in context.row_sources().keys() {
            tokio::spawn(follow_rows(
                Arc::clone(&context),
                source.clone(),
                messages.clone(),
            ));
        }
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
            shown,
            live: Arc::clone(&live),
            emitted,
            pending: BTreeMap::new(),
            next_request: 0,
            run,
            change_revisions: BTreeMap::new(),
            messages: messages.downgrade(),
        };
        tokio::spawn(task.run(inbox));
        (Self { messages, live }, ReviewEvents { events })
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

impl SubjectServer for ReviewServer {
    type Subject = api::Change;

    async fn snapshot(
        &self,
        change: &ChangeName,
    ) -> exn::Result<Snapshot<ChangeContent>, SubjectSnapshotError> {
        let change = wire::change_id(change).ok_or_raise(|| SubjectSnapshotError::NotKnown)?;
        let (answer, answered) = oneshot::channel();
        let asked = self.messages.send(Message::ChangeSnapshot(change, answer));
        let Ok(snapshot) = asked.map_err(drop).and(answered.await.map_err(drop)) else {
            exn::bail!(SubjectSnapshotError::Unavailable);
        };
        snapshot.ok_or_raise(|| SubjectSnapshotError::NotKnown)
    }

    fn publisher(&self) -> &SubjectPublisher<api::Change> {
        &self.live.changes
    }

    fn followers_changed(&self, change: &ChangeName, followers: usize) {
        // A name that names no change has no followers that review could work for.
        if let Some(change) = wire::change_id(change) {
            self.send(Input::ChangeFollowersChanged {
                change,
                followers: u32::try_from(followers).unwrap_or(u32::MAX),
            });
        }
    }
}

/// The task that owns review and the inbox: it hands review one input at a time, carries out what review returns,
/// hands the inbox what a source of rows states and each event of review, and publishes the inbox when that
/// made it another one.
struct Task<C> {
    context: Arc<C>,
    review: Review,
    /// The inbox. It hears review here, in the order in which review said things, and misses nothing.
    shown: InboxProjection,
    live: Arc<Live>,
    emitted: mpsc::UnboundedSender<ReviewEvent>,
    pending: BTreeMap<RequestId, oneshot::Sender<Reply>>,
    next_request: u64,
    run: RunId,
    /// The revision of each change that was ever published: how often its followers were told what became of it.
    /// It stays when the change leaves, so a change that comes back goes on from where it was.
    change_revisions: BTreeMap<ChangeId, Revision>,
    /// Where what the clones answer comes back to this task. The task holds no handle of its own,
    /// so it ends when the last handle of review is gone.
    messages: mpsc::WeakUnboundedSender<Message>,
}

impl<C: ReviewContext> Task<C> {
    async fn run(mut self, mut messages: mpsc::UnboundedReceiver<Message>) {
        self.start_from_what_was_kept().await;
        while let Some(message) = messages.recv().await {
            let input = match message {
                Message::Input(input) => input,
                Message::Stated(source, stated) => {
                    // The inbox is published once, when it has the rows too: with the branches alone it would
                    // show a pull request of one of them as a change that no checkout has.
                    let branches = stated.branches();
                    self.take(Input::BranchesStated {
                        source: source.clone(),
                        stated: branches,
                    })
                    .await;
                    self.shown.stated(&source, stated);
                    self.publish_the_inbox();
                    continue;
                }
                Message::Request(request, answer) => {
                    let id = RequestId::new(self.next_request);
                    self.next_request += 1;
                    self.pending.insert(id, answer);
                    Input::Requested { id, request }
                }
                Message::ChangeSnapshot(change, answer) => {
                    // A follower that went away takes no snapshot.
                    let _ = answer.send(self.change_snapshot(&change));
                    continue;
                }
            };
            self.handle(input).await;
        }
    }

    /// Hands review `input`, carries out what it returns, and publishes the inbox when what review said
    /// made it another one.
    async fn handle(&mut self, input: Input) {
        self.take(input).await;
        self.publish_the_inbox();
    }

    /// Hands review `input`, and carries out what it returns. The inbox hears each event among it.
    async fn take(&mut self, input: Input) {
        for output in self.review.handle(input, chrono::Utc::now()) {
            self.carry_out(output).await;
        }
    }

    /// Works the inbox out again when it heard something, and publishes it when it is another one.
    fn publish_the_inbox(&mut self) {
        if let Some(inbox) = self.shown.settle(self.review.changes()) {
            let inbox = wire::inbox(inbox);
            self.publish(inbox);
        }
    }

    /// Hands review what the stores kept of each forge in a run before.
    /// With stores that cannot be read, review starts from nothing, and holds what its forges say in this run.
    async fn start_from_what_was_kept(&mut self) {
        let known = match self.context.stores().known_pull_requests().load().await {
            Ok(known) => known,
            Err(error) => {
                tracing::warn!(error = ?error, "what the forges last said could not be loaded");
                return;
            }
        };
        self.handle(Input::KnownPullRequestsLoaded { known }).await;
    }

    async fn carry_out(&mut self, output: Output) {
        let context = &*self.context;
        match output {
            Output::AskNow { host } => {
                if let Some(forge) = context.forges().get(&host) {
                    forge.source.ask_now().await;
                }
            }
            Output::FeedsWork => {
                for forge in context.forges().values() {
                    forge.source.work().await;
                }
            }
            Output::FeedsRest => {
                for forge in context.forges().values() {
                    forge.source.rest().await;
                }
            }
            Output::LookAt {
                host,
                pull_requests,
            } => {
                if let Some(forge) = context.forges().get(&host) {
                    forge.source.look_at(pull_requests).await;
                }
            }
            Output::Fetch { change, head } => {
                // The clones fetch and read for as long as it takes, on a task of their own: review goes on.
                if let Some(messages) = self.messages.upgrade() {
                    tokio::spawn(fetch(Arc::clone(&self.context), change, head, messages));
                }
            }
            Output::SaveKnownPullRequests(known) => {
                // Saved here, and not on a task of its own: a root is never overtaken by one that was said before it.
                if let Err(error) = context.stores().known_pull_requests().save(&known).await {
                    tracing::warn!(host = %known.host(), error = ?error, "what a forge last said could not be kept");
                }
            }
            Output::PublishChange { change, update } => {
                let revision = self.change_revisions.entry(change.clone()).or_default();
                *revision = revision.next();
                self.live.changes.publish(
                    &wire::change_name(&change),
                    *revision,
                    wire::content_change(&update),
                );
            }
            Output::Emit(event) => {
                // The inbox first, and then whoever the daemon routes it to.
                self.shown.heard(&event);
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

    /// What `change` is now, under the revision of what its followers were last told.
    /// `None` when review does not know the change.
    ///
    /// Review holds what a change is before it says what became of it, and this task carries that out before it
    /// takes the next message: a snapshot holds every change of the revision it names.
    fn change_snapshot(&self, change: &ChangeId) -> Option<Snapshot<ChangeContent>> {
        let content = self.review.content(change)?;
        Some(Snapshot {
            run: self.run,
            revision: self
                .change_revisions
                .get(change)
                .copied()
                .unwrap_or_default(),
            state: wire::content(content),
        })
    }

    /// Takes in the inbox as it is now, and publishes each part of it that changed under the next revision.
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

/// Asks the clones for the head `head` of `change` and for what it changes, and hands review the answer.
///
/// Review decides on the error on top. What caused it is logged here, where it stops.
async fn fetch<C: ReviewContext>(
    context: Arc<C>,
    change: ChangeId,
    head: HeadToFetch,
    messages: mpsc::UnboundedSender<Message>,
) {
    let clones = context.clones();
    let failed = |error: FetchError| Input::FetchFailed {
        change: change.clone(),
        head: head.head.clone(),
        error,
    };
    let input = match clones.fetch(&head).await {
        Ok(range) => match clones.read(&head.repository, &range).await {
            Ok(diff) => Input::Fetched {
                change: change.clone(),
                range,
                diff,
            },
            Err(error) => {
                tracing::warn!(%change, head = %head.head, error = ?error, "a head that was fetched could not be read");
                failed(FetchError::Failed)
            }
        },
        Err(error) => {
            tracing::warn!(%change, head = %head.head, error = ?error, "a head could not be fetched");
            failed((*error).clone())
        }
    };
    // Review may be gone by now, and then nobody waits for the answer.
    let _ = messages.send(Message::Input(input));
}

/// Hands the task what the source of rows `source` states, each time it does, until review is gone.
async fn follow_rows<C: ReviewContext>(
    context: Arc<C>,
    source: SourceId,
    messages: mpsc::UnboundedSender<Message>,
) {
    let Some(rows) = context.row_sources().get(&source) else {
        return;
    };
    loop {
        let stated = rows.source.next().await;
        if messages
            .send(Message::Stated(source.clone(), stated))
            .is_err()
        {
            return;
        }
    }
}

/// Hands review every delivery of the forge of `host`, and every failure, until review is gone.
async fn follow_forge<C: ReviewContext>(
    context: Arc<C>,
    host: ForgeHost,
    messages: mpsc::UnboundedSender<Message>,
) {
    let Some(forge) = context.forges().get(&host) else {
        return;
    };
    loop {
        let input = match forge.source.next().await {
            Ok(delivery) => Input::Delivered(delivery),
            Err(error) => {
                tracing::warn!(%host, error = ?error, "a forge could not be asked");
                Input::FeedFailed {
                    host: host.clone(),
                    error: (*error).clone(),
                }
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
    async fn review_whose_task_is_gone_answers_an_operation_and_a_follower_as_unavailable() {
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
                changes: SubjectPublisher::new(),
            }),
        };

        let reply = review
            .carry_out(ReviewOperation::Refresh(Refresh::default()))
            .await;
        let change = ChangeName {
            repository: "example.com/acme/widgets".parse().expect("a repository"),
            branch: "feature/one".to_owned(),
        };
        let snapshot = SubjectServer::snapshot(&review, &change).await;

        assert_eq!(reply, Reply::unavailable());
        assert_eq!(
            *snapshot.expect_err("no task to ask"),
            SubjectSnapshotError::Unavailable
        );
    }
}
