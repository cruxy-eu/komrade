//! The one task that owns review and the inbox, and the handle through which the control server and the daemon
//! reach it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use backon::{BackoffBuilder, ExponentialBackoff, ExponentialBuilder};
use exn::OptionExt;
use komrade_control_api::{Actor, Revision, RunId, Snapshot};
use komrade_control_server::{
    Closing, FeatureServer, MayFollow, MeIs, Publisher, Reply, SnapshotError, SubjectPublisher,
    SubjectServer, SubjectSnapshotError,
};
use komrade_kernel::{ItemNumber, Repository, RepositoryCode};
use komrade_review::{
    Answer, AskForge, BaseRead, ChangeHead, ChangeId, ChangeMarksStore, Clones, CommitId,
    CommitRange, CommitsSince, ContentError, DiffNotSaved, DiffStore, DraftRequest, FeedError,
    FeedNews, FetchError, FetchFrom, FetchedHead, FileOf, FilesAtHead, FilesRead, ForgeContent,
    ForgeHost, ForgeSwitch, FoundTitles, HeadToFetch, Input, KnownContentStore,
    KnownPullRequestsStore, LookedUp, MarkError, MarkedRead, MergeEnded, MergeWhat, Mergeable,
    MergeableError, MergedAt, MergedBranch, NewSince, NotMerged, Output, PullRequestContent,
    PullRequestFeed, PullRequestId, PullRequestMerge, PullRequestNumber, ReadError, Request,
    Review, ReviewConfig, ReviewEvent, ReviewLogNotLoaded, ReviewLogNotSaved, ReviewStore,
    ReviewStores, SinceMark, SourceId, Stands, Thread, Ticket, TitleWords, TitlesKnown,
};
use komrade_review_api::{
    self as api, ChangeContent, ChangeName, CheckPullRequests, Inbox, InboxChange, InboxName,
    MarkRead, MarkSeen, MarkUnread, MarkViewed, ReadFile, ReadItemText, Refresh, ReviewOperation,
    UnmarkSeen, UnmarkViewed,
};
use komrade_review_inbox::{InboxProjection, RowSource, RowsStated};
use tokio::sync::{mpsc, oneshot, watch};

use crate::ReviewContext;
use crate::drafts::{self, Answer as DraftReply, Operation as Draft};
use crate::wire;

/// How long after a head could not be fetched ahead it is asked for again: ever longer apart, and never given up, as the
/// network may be back tomorrow.
const FETCH_AHEAD_AGAIN: ExponentialBuilder = ExponentialBuilder::new()
    .with_min_delay(Duration::from_secs(60))
    .with_max_delay(LONGEST_WAIT_AHEAD)
    .without_max_times();
const LONGEST_WAIT_AHEAD: Duration = Duration::from_secs(60 * 60);

/// Review inside a daemon: the handle of the task that owns it.
///
/// It is what the control server mounts, as the feature and as one kind of its subjects, the changes.
/// [`inboxes`](Self::inboxes) is the other kind, the inbox for each head that counts.
/// A clone reaches the same task.
#[derive(Clone)]
pub struct ReviewServer {
    messages: mpsc::UnboundedSender<Message>,
    live: Arc<Live>,
    looks: watch::Receiver<Looks>,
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
    /// The code of each repository that has one now, for the inbox.
    Codes(BTreeMap<Repository, RepositoryCode>),
    Request(Request, oneshot::Sender<Reply>),
    /// What I do with my draft on a change.
    Draft(ChangeId, DraftRequest, oneshot::Sender<Reply>),
    /// Whether review is kept current with nobody following it.
    Upkeep(Upkeep),
    /// Bring every forge up to date now, for nobody who follows review.
    BringUpToDate,
    /// How many follow the live state of review now.
    Followers(u32),
    /// How many follow the inbox for one head that counts now.
    InboxFollowers(ChangeHead, u32),
    /// What one change is now, for a follower that starts, with the head that counts for it. `None` is the answer
    /// for a change that review does not know.
    ChangeSnapshot(
        ChangeId,
        ChangeHead,
        oneshot::Sender<Option<Snapshot<ChangeContent>>>,
    ),
    /// What the inbox is now for the head that counts, for a follower that starts.
    InboxSnapshot(ChangeHead, oneshot::Sender<Snapshot<Inbox>>),
    /// Every branch that review knows a merged pull request of.
    Merges(oneshot::Sender<Vec<MergedBranch>>),
    /// The pull request of a change, as review knows it by now.
    PullRequest(ChangeId, oneshot::Sender<Option<PullRequestNumber>>),
    /// What a head has at a path. It is read in the clones, and review is not asked: a commit never changes.
    ReadFile(Repository, CommitId, String, oneshot::Sender<Reply>),
    /// Whether a change was merged at a commit.
    MergedAt(ChangeId, CommitId, oneshot::Sender<MergedAt>),
    /// What has a number in each of these repositories.
    LookUp(
        ItemNumber,
        BTreeSet<Repository>,
        AskForge,
        oneshot::Sender<BTreeMap<Repository, LookedUp>>,
    ),
    /// Which open pull requests and issues of these repositories have these words in their titles.
    Titles(
        TitleWords,
        BTreeSet<Repository>,
        AskForge,
        oneshot::Sender<TitlesKnown>,
    ),
}

/// When review keeps itself current: its feeds and its sources of rows work, or rest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Upkeep {
    /// Also with nobody following it.
    Always,
    /// While somebody follows it.
    #[default]
    WhileFollowed,
    /// Not even then, until somebody [looks](Looks) again: from then on it is as `WhileFollowed`.
    UntilLookedAt,
}

/// Who looks at review: those who follow the live state or the inbox for a head. Whoever begins to follow a change looks
/// once more, and is not counted among the followers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Looks {
    pub followers: u32,
    /// How often somebody began to follow review or a change of it, or asked for a refresh, which a client does when it comes to the front.
    pub times: u64,
}

/// The live state of review as it travels, under its revision, and where its changes are published.
struct Live {
    snapshot: Mutex<Snapshot<Inbox>>,
    publisher: Publisher<InboxChange>,
    /// Where what became of each followed change is published.
    changes: SubjectPublisher<api::Change>,
    /// Where what became of the inbox for each head that counts is published.
    inboxes: SubjectPublisher<api::CountedInbox>,
}

impl Live {
    /// What closes every stream of review once it is dropped.
    fn close_on_drop(&self) -> [Closing; 3] {
        [
            self.publisher.close_on_drop(),
            self.changes.close_on_drop(),
            self.inboxes.close_on_drop(),
        ]
    }

    /// What closes every stream of review when a panic drops it: of a task that tells review what is outside, without
    /// which the inbox would grow stale.
    fn close_on_panic(&self) -> [Closing; 3] {
        [
            self.publisher.close_on_panic(),
            self.changes.close_on_panic(),
            self.inboxes.close_on_panic(),
        ]
    }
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
    ///
    /// A message to an agent has `longest_message` bytes at most: as many as the mail takes, which the daemon knows.
    pub fn start<C: ReviewContext>(
        context: C,
        run: RunId,
        longest_message: usize,
    ) -> (Self, ReviewEvents) {
        let config = ReviewConfig::new(
            context
                .forges()
                .iter()
                .map(|(host, forge)| (host.clone(), forge.title.clone())),
        )
        .keeping_marks_for(context.keep_marks())
        .fetching_ahead(context.fetch_ahead())
        .keeping_contents(context.keep_content())
        .with_diffs_up_to(context.largest_diff())
        .with_messages_up_to(longest_message);
        let review = Review::new(config);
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
            inboxes: SubjectPublisher::new(),
        });

        for source in context.row_sources().keys() {
            tokio::spawn(follow_rows(
                Arc::clone(&context),
                source.clone(),
                messages.clone(),
                live.close_on_panic(),
            ));
        }
        for host in context.forges().keys() {
            tokio::spawn(follow_forge(
                Arc::clone(&context),
                host.clone(),
                messages.clone(),
                live.close_on_panic(),
            ));
        }
        let task = Task {
            context,
            review,
            shown,
            live: Arc::clone(&live),
            emitted,
            pending: BTreeMap::new(),
            drafts_pending: BTreeMap::new(),
            merged_at_pending: BTreeMap::new(),
            look_ups_pending: BTreeMap::new(),
            titles_pending: BTreeMap::new(),
            next_request: 0,
            run,
            change_revisions: BTreeMap::new(),
            counted: BTreeMap::new(),
            followers: 0,
            inbox_followers: BTreeMap::new(),
            change_followers: BTreeMap::new(),
            works: false,
            upkeep: Upkeep::default(),
            looks: watch::Sender::new(Looks::default()),
            ahead_again: BTreeMap::new(),
            messages: messages.downgrade(),
            next: VecDeque::new(),
        };
        let looks = task.looks.subscribe();
        tokio::spawn(task.run(inbox));
        let review = Self {
            messages,
            live,
            looks,
        };
        (review, ReviewEvents { events })
    }

    /// The inbox for each head that counts, as a kind of subject that the control server mounts.
    pub fn inboxes(&self) -> ReviewInboxes {
        ReviewInboxes {
            review: self.clone(),
        }
    }

    /// Every branch that review knows a merged pull request of, with each one.
    ///
    /// [`ReviewEvent::PullRequestMerged`] says that one was learned, once, and a bus can lose it: whoever acts on
    /// them reads them here when it starts, and after it missed an event. `None` when review is gone.
    pub async fn merges(&self) -> Option<Vec<MergedBranch>> {
        let (answer, answered) = oneshot::channel();
        self.send(Message::Merges(answer));
        answered.await.ok()
    }

    /// The pull request of `change` as its row shows it, open or not. No forge is asked: `None` when review knows none, and
    /// when it is gone.
    pub async fn pull_request(&self, change: ChangeId) -> Option<PullRequestNumber> {
        let (answer, answered) = oneshot::channel();
        self.send(Message::PullRequest(change, answer));
        answered.await.ok().flatten()
    }

    /// For how long a forge is waited for when someone asks whether a commit was merged, how the pull requests of some
    /// branches stand, what has a number, or what its text is.
    pub const MERGED_AT_LIMIT: Duration = Duration::from_secs(5);

    /// For how long whoever merges waits for the forge, which is asked before the merge and may be after it too. A client
    /// waits thirty seconds for an answer. The merge itself ends when it ends.
    pub const MERGE_LIMIT: Duration = Duration::from_secs(20);

    /// For how long a forge is waited for when it is asked what a pull request says in full, which nobody waits for: what
    /// the forge said before is on the screen.
    pub const CONTENT_LIMIT: Duration = Duration::from_secs(60);

    /// Whether `change` was merged with its head at exactly `commit`, the commit that is checked out.
    /// `None` when review is gone.
    ///
    /// When what the forge said before does not say so, it is asked once, for this branch alone, also while nobody
    /// follows review and its feed rests. After [`MERGED_AT_LIMIT`](Self::MERGED_AT_LIMIT) it counts as a forge that
    /// gave no answer. What it answers is kept, also when it answers later than that, so the next one who asks
    /// needs no forge for a merge.
    pub async fn merged_at(&self, change: ChangeId, commit: CommitId) -> Option<MergedAt> {
        let (answer, answered) = oneshot::channel();
        self.send(Message::MergedAt(change, commit, answer));
        answered.await.ok()
    }

    /// What has `number` in each of `repositories`: a pull request, an issue, or nothing. `None` when review is gone.
    ///
    /// The forge of each is asked once, unless it is switched off, also while nobody follows review, and nothing of the
    /// answer is kept. An open pull request that review knows is the answer when its forge gives none.
    pub async fn look_up(
        &self,
        number: ItemNumber,
        repositories: BTreeSet<Repository>,
        ask: AskForge,
    ) -> Option<BTreeMap<Repository, LookedUp>> {
        let (answer, answered) = oneshot::channel();
        self.send(Message::LookUp(number, repositories, ask, answer));
        answered.await.ok()
    }

    /// Which open pull requests and issues of `repositories` have every one of `words` in their titles. `None` when
    /// review is gone.
    ///
    /// Each forge is asked once at most, as `ask` says, also while nobody follows review, and nothing of the answer is
    /// kept. The open pull requests that review knows are in the answer in any case.
    pub async fn titles(
        &self,
        words: TitleWords,
        repositories: BTreeSet<Repository>,
        ask: AskForge,
    ) -> Option<TitlesKnown> {
        let (answer, answered) = oneshot::channel();
        self.send(Message::Titles(words, repositories, ask, answer));
        answered.await.ok()
    }

    /// The repositories have these `codes` now, and no other has one: the inbox shows each pull request with the code
    /// of its repository. It holds none until it is told.
    pub fn state_codes(&self, codes: BTreeMap<Repository, RepositoryCode>) {
        self.send(Message::Codes(codes));
    }

    /// Has review keep itself current as `upkeep` says from now on.
    pub fn keep_up(&self, upkeep: Upkeep) {
        self.send(Message::Upkeep(upkeep));
    }

    /// Asks every forge that is not switched off now, for nobody in particular.
    pub fn bring_up_to_date(&self) {
        self.send(Message::BringUpToDate);
    }

    /// Switches the forge of `host` on or off. What it last said stays.
    pub fn switch_forge(&self, host: ForgeHost, switch: ForgeSwitch) {
        self.send(Message::Input(Input::ForgeSwitched { host, switch }));
    }

    /// Who looks at review, each time that is another one. It ends with review.
    pub fn looks(&self) -> watch::Receiver<Looks> {
        self.looks.clone()
    }

    fn send(&self, message: Message) {
        // The task runs while a handle lives, so the channel is open.
        let _ = self.messages.send(message);
    }

    /// Has review do something with what I write, which is mine alone.
    async fn draft(&self, actor: &Actor, operation: Draft) -> Reply {
        match actor {
            Actor::Me => self.on_draft(operation).await,
            Actor::Session { .. } => DraftReply::reply(Err(api::DraftError::NotYours)),
        }
    }

    /// The same, for whoever may ask it.
    async fn on_draft(&self, operation: Draft) -> Reply {
        let (change, request) = match drafts::asked(operation) {
            Ok(asked) => asked,
            Err(error) => return DraftReply::reply(Err(error)),
        };
        let (answer, answered) = oneshot::channel();
        self.send(Message::Draft(change, request, answer));
        answered.await.unwrap_or_else(|_| Reply::unavailable())
    }

    /// Asks the task, and waits for its answer.
    async fn ask(&self, request: Request) -> Reply {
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
}

/// The inbox of review for each head that counts as unread, as subjects of review: the handle of the same task.
#[derive(Clone)]
pub struct ReviewInboxes {
    review: ReviewServer,
}

impl SubjectServer for ReviewInboxes {
    type Subject = api::CountedInbox;

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(
        &self,
        name: &InboxName,
    ) -> exn::Result<Snapshot<Inbox>, SubjectSnapshotError> {
        let (answer, answered) = oneshot::channel();
        let asked = self
            .review
            .messages
            .send(Message::InboxSnapshot(wire::head(name.unread), answer));
        let Ok(snapshot) = asked.map_err(drop).and(answered.await.map_err(drop)) else {
            exn::bail!(SubjectSnapshotError::Unavailable);
        };
        Ok(snapshot)
    }

    fn publisher(&self) -> &SubjectPublisher<api::CountedInbox> {
        &self.review.live.inboxes
    }

    fn followers_changed(&self, name: &InboxName, followers: usize) {
        self.review.send(Message::InboxFollowers(
            wire::head(name.unread),
            u32::try_from(followers).unwrap_or(u32::MAX),
        ));
    }
}

impl FeatureServer for ReviewServer {
    type Feature = api::Review;

    /// What I write goes to an agent as mine, so none may write it.
    fn me_is(&self) -> MeIs {
        MeIs::NoAgent
    }

    async fn carry_out(&self, actor: Actor, operation: ReviewOperation) -> Reply {
        match operation {
            ReviewOperation::AddComment(add) => self.draft(&actor, Draft::Add(add)).await,
            ReviewOperation::ChangeComment(change) => {
                self.draft(&actor, Draft::Change(change)).await
            }
            ReviewOperation::DeleteComment(delete) => {
                self.draft(&actor, Draft::Delete(delete)).await
            }
            ReviewOperation::RestoreComment(restore) => {
                self.draft(&actor, Draft::Restore(restore)).await
            }
            ReviewOperation::ReplyToThread(reply) => {
                self.on_draft(Draft::Reply(reply, drafts::caller(actor)))
                    .await
            }
            ReviewOperation::ResolveThread(resolve) => {
                self.on_draft(Draft::Resolve(resolve, drafts::caller(actor)))
                    .await
            }
            ReviewOperation::ReopenThread(reopen) => {
                self.draft(&actor, Draft::Reopen(reopen)).await
            }
            ReviewOperation::TakeCommentsToSend(take) => {
                self.draft(&actor, Draft::Take(take)).await
            }
            ReviewOperation::FinishReview(finish) => {
                self.draft(&actor, Draft::Finish(finish)).await
            }
            ReviewOperation::ReviewAsText(read) => self.draft(&actor, Draft::AsText(read)).await,
            ReviewOperation::EndSending(end) => self.draft(&actor, Draft::End(end)).await,
            ReviewOperation::Refresh(Refresh { repository }) => {
                self.ask(Request::Refresh { repository }).await
            }
            ReviewOperation::MarkRead(mark) => match wire::marked_read(&mark) {
                Some(request) => self.ask(request).await,
                None => Reply::of::<MarkRead>(Err(api::MarkError::UnknownChange {
                    repository: mark.repository,
                    branch: mark.branch,
                })),
            },
            ReviewOperation::MarkSeen(mark) => match wire::marked_seen(mark) {
                Ok((change, seen)) => self.ask(Request::MarkSeen { change, seen }).await,
                Err(error) => Reply::of::<MarkSeen>(Err(error)),
            },
            ReviewOperation::UnmarkSeen(mark) => match wire::unmarked_seen(mark) {
                Ok(change) => self.ask(Request::UnmarkSeen { change }).await,
                Err(error) => Reply::of::<UnmarkSeen>(Err(error)),
            },
            ReviewOperation::MarkViewed(mark) => match wire::marked_viewed(mark) {
                Ok(request) => self.ask(request).await,
                Err(error) => Reply::of::<MarkViewed>(Err(error)),
            },
            ReviewOperation::UnmarkViewed(mark) => match wire::unmarked_viewed(mark) {
                Ok(request) => self.ask(request).await,
                Err(error) => Reply::of::<UnmarkViewed>(Err(error)),
            },
            ReviewOperation::CheckPullRequests(check) => match wire::branches_to_check(check) {
                Ok(branches) => self.ask(Request::CheckPullRequests { branches }).await,
                Err(error) => Reply::of::<CheckPullRequests>(Err(error)),
            },
            ReviewOperation::ReadItemText(ReadItemText { repository, number }) => {
                self.ask(Request::ReadItemText { repository, number }).await
            }
            ReviewOperation::CanMerge(ask) => match (&actor, wire::can_merge(ask)) {
                (Actor::Session { .. }, _) => {
                    Reply::of::<api::CanMerge>(Err(api::CanMergeError::NotYours))
                }
                (Actor::Me, Ok(request)) => self.ask(request).await,
                (Actor::Me, Err(error)) => Reply::of::<api::CanMerge>(Err(error)),
            },
            ReviewOperation::Merge(merge) => match (&actor, wire::merge(merge)) {
                (Actor::Session { .. }, _) => {
                    Reply::of::<api::Merge>(Err(api::MergeError::NotYours))
                }
                (Actor::Me, Ok(request)) => self.ask(request).await,
                (Actor::Me, Err(error)) => Reply::of::<api::Merge>(Err(error)),
            },
            ReviewOperation::ReadFile(ReadFile {
                repository,
                head,
                path,
            }) => {
                let Ok(commit) = CommitId::new(&head) else {
                    return Reply::of::<ReadFile>(Err(api::ReadFileError::NotHeld { head }));
                };
                let (answer, answered) = oneshot::channel();
                self.send(Message::ReadFile(repository, commit, path, answer));
                answered.await.unwrap_or_else(|_| Reply::unavailable())
            }
            ReviewOperation::MarkUnread(mark) => match wire::marked_unread(&mark) {
                Some(request) => self.ask(request).await,
                None => Reply::of::<MarkUnread>(Err(api::MarkError::UnknownChange {
                    repository: mark.repository,
                    branch: mark.branch,
                })),
            },
        }
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<Inbox>, SnapshotError> {
        Ok(locked(&self.live.snapshot).clone())
    }

    fn publisher(&self) -> &Publisher<InboxChange> {
        &self.live.publisher
    }

    fn followers_changed(&self, followers: usize) {
        self.send(Message::Followers(
            u32::try_from(followers).unwrap_or(u32::MAX),
        ));
    }
}

impl SubjectServer for ReviewServer {
    type Subject = api::Change;

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(
        &self,
        change: &ChangeName,
    ) -> exn::Result<Snapshot<ChangeContent>, SubjectSnapshotError> {
        let (change, unread) =
            wire::change_id(change).ok_or_raise(|| SubjectSnapshotError::NotKnown)?;
        let (answer, answered) = oneshot::channel();
        let asked = self
            .messages
            .send(Message::ChangeSnapshot(change, unread, answer));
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
        if let Some((change, unread)) = wire::change_id(change) {
            self.send(Message::Input(Input::ChangeFollowersChanged {
                change,
                unread,
                followers: u32::try_from(followers).unwrap_or(u32::MAX),
            }));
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
    pending: BTreeMap<Ticket, oneshot::Sender<Reply>>,
    /// Who waits to hear what became of my draft on a change.
    drafts_pending: BTreeMap<Ticket, (ChangeId, oneshot::Sender<Reply>)>,
    /// Who waits to hear whether a commit was merged.
    merged_at_pending: BTreeMap<Ticket, oneshot::Sender<MergedAt>>,
    /// Who waits to hear what has a number.
    look_ups_pending: BTreeMap<Ticket, oneshot::Sender<BTreeMap<Repository, LookedUp>>>,
    /// Who waits to hear which titles have some words.
    titles_pending: BTreeMap<Ticket, oneshot::Sender<TitlesKnown>>,
    next_request: u64,
    run: RunId,
    /// The revision of each change that was ever published, for each head that counts: how often its followers were
    /// told what became of it. It stays when the change leaves, so a change that comes back goes on from where it
    /// was.
    change_revisions: BTreeMap<(ChangeId, ChangeHead), Revision>,
    /// The inbox for each head that counts, as its followers were last told it, under its revision.
    /// It stays when nobody counts that head any more, so its revisions go on from where they were.
    counted: BTreeMap<ChangeHead, Snapshot<Inbox>>,
    /// How many follow the live state of review.
    followers: u32,
    /// How many follow the inbox for each head that counts.
    inbox_followers: BTreeMap<ChangeHead, u32>,
    /// How many follow each change, for each head that counts.
    change_followers: BTreeMap<(ChangeId, ChangeHead), u32>,
    /// Whether the sources of rows were last told that someone looks.
    works: bool,
    upkeep: Upkeep,
    looks: watch::Sender<Looks>,
    /// How long the next waits are for each head that could not be fetched ahead.
    ahead_again: BTreeMap<(ChangeId, CommitId), ExponentialBackoff>,
    /// Where what the clones answer comes back to this task. The task holds no handle of its own,
    /// so it ends when the last handle of review is gone.
    messages: mpsc::WeakUnboundedSender<Message>,
    /// What review hears before the next message.
    next: VecDeque<Input>,
}

impl<C: ReviewContext> Task<C> {
    async fn run(mut self, mut messages: mpsc::UnboundedReceiver<Message>) {
        let _closing = self.live.close_on_drop();
        self.start_from_what_was_kept().await;
        while let Some(message) = messages.recv().await {
            let input = match message {
                Message::Input(input) => {
                    if let Input::ChangeFollowersChanged {
                        change,
                        unread,
                        followers,
                    } = &input
                        && self.change_followed((change.clone(), *unread), *followers)
                    {
                        // Before review asks the forge for what is looked at: a feed that rested works again.
                        self.looked_at_again().await;
                    }
                    input
                }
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
                Message::Codes(codes) => {
                    self.shown.coded(codes);
                    self.publish_the_inbox();
                    continue;
                }
                Message::Request(request, answer) => {
                    if matches!(request, Request::Refresh { .. }) {
                        for rows in self.context.row_sources().values() {
                            rows.source.read_again().await;
                        }
                        self.looked_at_again().await;
                    }
                    let id = self.next_ticket();
                    self.pending.insert(id, answer);
                    Input::Requested { id, request }
                }
                Message::Draft(change, request, answer) => {
                    let id = self.next_ticket();
                    self.drafts_pending.insert(id, (change.clone(), answer));
                    Input::DraftAsked {
                        id,
                        change,
                        request,
                    }
                }
                Message::Upkeep(upkeep) => {
                    self.upkeep = upkeep;
                    self.work_or_rest().await;
                    continue;
                }
                Message::BringUpToDate => Input::BringUpToDate,
                Message::ReadFile(repository, head, path, answer) => {
                    let context = Arc::clone(&self.context);
                    tokio::spawn(async move {
                        let read = context.clones().file(&repository, &head, &path).await;
                        if let Err(error) = &read
                            && **error == ReadError::Failed
                        {
                            tracing::warn!(%repository, %head, ?error, "a file was not read");
                        }
                        let read = read.map_err(|error| (*error).clone());
                        let read = wire::file_at_head(read, &head, path);
                        let _ = answer.send(Reply::of::<ReadFile>(read));
                    });
                    continue;
                }
                Message::Followers(followers) => {
                    self.followers = followers;
                    self.feeds_followed().await;
                    continue;
                }
                Message::InboxFollowers(unread, followers) => {
                    self.inbox_followed(unread, followers);
                    self.feeds_followed().await;
                    continue;
                }
                Message::ChangeSnapshot(change, unread, answer) => {
                    // A follower that went away takes no snapshot.
                    let _ = answer.send(self.change_snapshot(&change, unread));
                    continue;
                }
                Message::Merges(answer) => {
                    // Whoever asked and went away takes no answer.
                    let _ = answer.send(self.review.changes().merges().cloned().collect());
                    continue;
                }
                Message::PullRequest(change, answer) => {
                    let _ = answer.send(self.review.changes().pull_request(&change));
                    continue;
                }
                Message::MergedAt(change, commit, answer) => {
                    let id = self.next_ticket();
                    self.merged_at_pending.insert(id, answer);
                    Input::MergedAtAsked { id, change, commit }
                }
                Message::LookUp(number, repositories, ask, answer) => {
                    let id = self.next_ticket();
                    self.look_ups_pending.insert(id, answer);
                    Input::LookUpAsked {
                        id,
                        number,
                        repositories,
                        ask,
                    }
                }
                Message::Titles(words, repositories, ask, answer) => {
                    let id = self.next_ticket();
                    self.titles_pending.insert(id, answer);
                    Input::TitlesAsked {
                        id,
                        words,
                        repositories,
                        ask,
                    }
                }
                Message::InboxSnapshot(unread, answer) => {
                    let snapshot = self.inbox_snapshot(unread);
                    // A follower that went away takes no snapshot.
                    let _ = answer.send(snapshot);
                    continue;
                }
            };
            self.handle(input).await;
        }
    }

    fn next_ticket(&mut self) -> Ticket {
        let id = Ticket::new(self.next_request);
        self.next_request += 1;
        id
    }

    /// Hands review `input`, carries out what it returns, and publishes the inbox when what review said
    /// made it another one.
    async fn handle(&mut self, input: Input) {
        self.take(input).await;
        self.publish_the_inbox();
    }

    /// Hands review `input`, and carries out what it returns. The inbox hears each event among it.
    async fn take(&mut self, input: Input) {
        let mut input = Some(input);
        while let Some(taken) = input {
            if let Input::FetchedAhead { change, head, .. }
            | Input::Fetched {
                change,
                range: CommitRange { head, .. },
                ..
            } = &taken
            {
                // Its waits begin anew, should it ever be asked for again.
                self.ahead_again.remove(&(change.clone(), head.clone()));
            }
            for output in self.review.handle(taken, chrono::Utc::now()) {
                self.carry_out(output).await;
            }
            input = self.next.pop_front();
        }
    }

    /// Works the inbox out again when it heard something, and publishes each one that is another one.
    fn publish_the_inbox(&mut self) {
        let settled = self.shown.settle(self.review.changes());
        let inbox = settled.inbox.map(wire::inbox);
        let counted: Vec<(ChangeHead, Inbox)> = settled
            .counted
            .into_iter()
            .map(|(unread, inbox)| (unread, wire::inbox(inbox)))
            .collect();
        if let Some(inbox) = inbox {
            self.publish(inbox);
        }
        for (unread, inbox) in counted {
            self.publish_counted(unread, inbox);
        }
    }

    /// Counts who follows review: the live state, or the inbox for either head. Whoever begins to finds it current.
    async fn feeds_followed(&mut self) {
        let followers = self
            .inbox_followers
            .values()
            .fold(self.followers, |all, followers| {
                all.saturating_add(*followers)
            });
        let before = self.looks.borrow().followers;
        if followers == before {
            return;
        }
        let worked = self.works;
        self.looks.send_modify(|looks| looks.followers = followers);
        if followers > before {
            self.looked_at_again().await;
        }
        self.work_or_rest().await;
        if before == 0 && worked {
            // The feeds were not told to begin, which has them ask.
            self.handle(Input::BringUpToDate).await;
        }
    }

    /// `followers` follow the change now, for that head. Whether somebody began to.
    fn change_followed(&mut self, change: (ChangeId, ChangeHead), followers: u32) -> bool {
        let before = match followers {
            0 => self.change_followers.remove(&change),
            _ => self.change_followers.insert(change, followers),
        };
        followers > before.unwrap_or(0)
    }

    /// Somebody looks who did not before: review that was to rest until then works for them.
    async fn looked_at_again(&mut self) {
        self.looks.send_modify(|looks| looks.times += 1);
        if self.upkeep == Upkeep::UntilLookedAt {
            self.upkeep = Upkeep::WhileFollowed;
            self.work_or_rest().await;
        }
    }

    /// Tells the feeds and the sources of rows to work or to rest, when they do the other.
    async fn work_or_rest(&mut self) {
        let followers = self.looks.borrow().followers;
        let works_for = match self.upkeep {
            Upkeep::Always => followers.max(1),
            Upkeep::WhileFollowed => followers,
            Upkeep::UntilLookedAt => 0,
        };
        let works = works_for > 0;
        if works != std::mem::replace(&mut self.works, works) {
            for rows in self.context.row_sources().values() {
                if works {
                    rows.source.work().await;
                } else {
                    rows.source.rest().await;
                }
            }
        }
        let followers = works_for;
        self.handle(Input::FollowersChanged { followers }).await;
    }

    /// `followers` follow the inbox for the head `unread` now: the inbox is worked out for that head while anyone
    /// does.
    fn inbox_followed(&mut self, unread: ChangeHead, followers: u32) {
        if followers == 0 {
            self.inbox_followers.remove(&unread);
            self.shown.stop_counting(unread);
            return;
        }
        if self.inbox_followers.insert(unread, followers).is_none() {
            let inbox = wire::inbox(self.shown.count(unread, self.review.changes()));
            self.publish_counted(unread, inbox);
        }
    }

    /// What the inbox is for the head `unread`, under the revision of what its followers were last told.
    fn inbox_snapshot(&mut self, unread: ChangeHead) -> Snapshot<Inbox> {
        if self.shown.counted(unread).is_none() {
            // A follower that is not counted yet: its count arrives on its own, and the snapshot is right already.
            let inbox = wire::inbox(self.shown.count(unread, self.review.changes()));
            self.publish_counted(unread, inbox);
        }
        self.counted
            .get(&unread)
            .cloned()
            .unwrap_or_else(|| Snapshot {
                run: self.run,
                revision: Revision::INITIAL,
                state: Inbox::default(),
            })
    }

    /// Takes in the inbox for the head `unread` as it is now, and publishes each part of it that changed under the
    /// next revision.
    fn publish_counted(&mut self, unread: ChangeHead, next: Inbox) {
        let run = self.run;
        let held = self.counted.entry(unread).or_insert_with(|| Snapshot {
            run,
            revision: Revision::INITIAL,
            state: Inbox::default(),
        });
        let changes = held.state.changes_to(&next);
        held.state = next;
        let name = InboxName {
            unread: wire::unread(unread),
        };
        for change in changes {
            held.revision = held.revision.next();
            self.live.inboxes.publish(&name, held.revision, change);
        }
    }

    /// Hands review what the stores kept of each forge and of the marks of each change in a run before.
    /// With stores that cannot be read, review starts from nothing, and holds what it is told in this run.
    async fn start_from_what_was_kept(&mut self) {
        match self.context.stores().known_pull_requests().load().await {
            Ok(known) => self.handle(Input::KnownPullRequestsLoaded { known }).await,
            Err(error) => {
                tracing::warn!(error = ?error, "what the forges last said could not be loaded");
            }
        }
        match self.context.stores().change_marks().load().await {
            Ok(marks) => self.handle(Input::ChangeMarksLoaded(marks)).await,
            Err(error) => {
                tracing::warn!(error = ?error, "the marks of the changes could not be loaded, so none is kept in this run");
                self.handle(Input::ChangeMarksNotLoaded).await;
            }
        }
        let logs = self.list_review_logs().await;
        self.handle(logs).await;
        match self.context.stores().known_content().list().await {
            Ok(kept) => self.handle(Input::KnownContentListed { kept }).await,
            Err(error) => {
                tracing::warn!(%error, "it could not be read of which pull requests something is kept");
            }
        }
    }

    async fn list_review_logs(&self) -> Input {
        match self.context.stores().review_logs().list().await {
            Ok(logs) => Input::ReviewLogsListed(logs),
            Err(error) => {
                tracing::warn!(%error, "it could not be read which changes something was written about");
                Input::ReviewLogsNotListed
            }
        }
    }

    async fn carry_out(&mut self, output: Output) {
        let context = &*self.context;
        match output {
            Output::AskNow { host } => {
                if let Some(forge) = context.forges().get(&host) {
                    forge.source.ask_now().await;
                }
            }
            Output::FeedWorks { host } => {
                if let Some(forge) = context.forges().get(&host) {
                    forge.source.work().await;
                }
            }
            Output::FeedRests { host } => {
                if let Some(forge) = context.forges().get(&host) {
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
            Output::LookForMerges { host, branches } => {
                if let Some(forge) = context.forges().get(&host) {
                    forge.source.look_for_merges(branches).await;
                }
            }
            Output::AskMergedFrom { id, host, branches } => {
                tokio::spawn(ask_merged_from(
                    Arc::clone(&self.context),
                    Asked { id, host, branches },
                    self.messages.clone(),
                ));
            }
            Output::AnswerMergedAt { id, answer } => {
                if let Some(pending) = self.merged_at_pending.remove(&id) {
                    // Whoever asked and went away takes no answer.
                    let _ = pending.send(answer);
                }
            }
            Output::AskItems {
                id,
                host,
                number,
                repositories,
            } => {
                let question = LookUp {
                    id,
                    host,
                    number,
                    repositories,
                };
                let context = Arc::clone(&self.context);
                tokio::spawn(ask_items(context, question, self.messages.clone()));
            }
            Output::AskTitles {
                id,
                host,
                words,
                repositories,
            } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let answer = ask_titles(&*context, &host, words, repositories).await;
                    if let Some(messages) = messages.upgrade() {
                        // Review may be gone by now, and then nobody waits for the answer.
                        let answered = Input::TitlesAnswered { id, host, answer };
                        let _ = messages.send(Message::Input(answered));
                    }
                });
            }
            Output::AnswerTitles { id, answer } => {
                if let Some(pending) = self.titles_pending.remove(&id) {
                    // Whoever asked and went away takes no answer.
                    let _ = pending.send(answer);
                }
            }
            Output::AskItemText {
                id,
                host,
                repository,
                number,
            } => {
                let question = ReadText {
                    id,
                    host,
                    repository,
                    number,
                };
                let context = Arc::clone(&self.context);
                tokio::spawn(ask_item_text(context, question, self.messages.clone()));
            }
            Output::AskMergeable {
                id,
                host,
                pull_request,
            } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let answer = ask_mergeable(&*context, &host, pull_request).await;
                    if let Some(messages) = messages.upgrade() {
                        // Review may be gone by now, and then nobody waits for the answer.
                        let answered = Input::MergeableAnswered { id, answer };
                        let _ = messages.send(Message::Input(answered));
                    }
                });
            }
            Output::Merge {
                id,
                host,
                pull_request,
                what,
            } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                // It is a task of its own, so whoever asked may go: the merge ends all the same.
                tokio::spawn(async move {
                    let say = |input| {
                        // Review may be gone by now, and then nobody waits for the answer.
                        if let Some(messages) = messages.upgrade() {
                            let _ = messages.send(Message::Input(input));
                        }
                    };
                    // And one more, for a build that goes on after a panic: there a fault in an adapter ends the merge,
                    // and not what tells its end. The daemon as it is released ends with any panic. That is safe too: a
                    // merge is on no disk, so none is sent again, and the feed says what came of it.
                    let mut merge =
                        tokio::spawn(
                            async move { merge(&*context, &host, pull_request, what).await },
                        );
                    let limit = ReviewServer::MERGE_LIMIT;
                    let answer = match tokio::time::timeout(limit, &mut merge).await {
                        Ok(answer) => answer,
                        Err(_) => {
                            let reason = format!(
                                "its forge did not answer within {} seconds, and the merge may still be sent",
                                limit.as_secs()
                            );
                            say(Input::MergeIsLate { id, reason });
                            merge.await
                        }
                    };
                    let answer = answer.unwrap_or_else(|_| {
                        Err(NotMerged::NotKnown {
                            reason: "komrade failed as it merged".into(),
                        })
                        .into()
                    });
                    say(Input::MergeAnswered { id, answer });
                });
            }
            Output::ReadContent { host, pull_request } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let answer = read_content(&*context, &host, pull_request.clone()).await;
                    let read = Input::ContentRead {
                        pull_request,
                        answer,
                    };
                    send(&messages, read);
                });
            }
            Output::AnswerLookUp { id, answer } => {
                if let Some(pending) = self.look_ups_pending.remove(&id) {
                    // Whoever asked and went away takes no answer.
                    let _ = pending.send(answer);
                }
            }
            Output::Fetch {
                change,
                head,
                from,
                count_from,
            } => {
                // The clones fetch and read for as long as it takes, on a task of their own: review goes on.
                if let Some(messages) = self.messages.upgrade() {
                    let asked = Fetch {
                        change,
                        head,
                        from,
                        count_from,
                    };
                    tokio::spawn(fetch(Arc::clone(&self.context), asked, messages));
                }
            }
            Output::FetchAhead {
                change,
                head,
                count_from,
            } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let input = fetch_ahead(&*context, change, &head, count_from).await;
                    send(&messages, input);
                });
            }
            Output::WaitToFetchAhead { change, head } => {
                let changes = self.review.changes();
                self.ahead_again
                    .retain(|(change, _), _| changes.summary(change).is_some());
                let waits = self
                    .ahead_again
                    .entry((change.clone(), head.clone()))
                    .or_insert_with(|| FETCH_AHEAD_AGAIN.build());
                let wait = waits.next().unwrap_or(LONGEST_WAIT_AHEAD);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(wait).await;
                    send(&messages, Input::WaitedToFetchAhead { change, head });
                });
            }
            Output::LookForCommits { repository, range } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let held = look_for_commits(&*context, &repository, &range).await;
                    send(
                        &messages,
                        Input::CommitsLookedFor {
                            repository,
                            range,
                            held,
                        },
                    );
                });
            }
            Output::ListHeads { repository } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    match context.clones().heads(&repository).await {
                        Ok(heads) => send(&messages, Input::HeadsListed { repository, heads }),
                        Err(error) => {
                            tracing::warn!(%repository, ?error, "the heads of a clone could not be read, so it keeps all of them");
                        }
                    }
                });
            }
            Output::LetGoOfHeads { repository, heads } => {
                let context = Arc::clone(&self.context);
                tokio::spawn(async move {
                    match context.clones().let_go(&repository, &heads).await {
                        Ok(()) => {
                            tracing::debug!(%repository, heads = heads.len(), "heads that nothing needs were let go");
                        }
                        Err(error) => {
                            tracing::warn!(%repository, ?error, "a clone could not let go of its heads");
                        }
                    }
                });
            }
            Output::Compare {
                change,
                seen,
                files,
            } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let now = files.range.clone();
                    let since = what_is_new(&*context, &change, &seen, files).await;
                    send(
                        &messages,
                        Input::Compared {
                            change,
                            seen,
                            now,
                            since,
                        },
                    );
                });
            }
            Output::SaveKnownPullRequests(known) => {
                // Saved here, and not on a task of its own: a root is never overtaken by one that was said before it.
                if let Err(error) = context.stores().known_pull_requests().save(&known).await {
                    tracing::warn!(host = %known.host(), error = ?error, "what a forge last said could not be kept");
                }
            }
            Output::LoadKnownContent { pull_request } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let content = context.stores().known_content().load(&pull_request).await;
                    let content = content.unwrap_or_else(|error| {
                        tracing::warn!(repository = %pull_request.repository, number = %pull_request.number, %error, "what a forge said of a pull request could not be loaded");
                        None
                    });
                    let loaded = Input::KnownContentLoaded {
                        pull_request,
                        content: content.map(Box::new),
                    };
                    send(&messages, loaded);
                });
            }
            Output::SaveKnownContent(content) => {
                // Saved here, as a root of a forge is: in the order in which review said so.
                if let Err(error) = context.stores().known_content().save(&content).await {
                    let PullRequestId { repository, number } = content.pull_request();
                    tracing::warn!(%repository, %number, %error, "what a forge said of a pull request could not be kept");
                }
            }
            Output::NoteSaidAgain { kept, now } => {
                if let Err(error) = context
                    .stores()
                    .known_content()
                    .said_again(&kept, now)
                    .await
                {
                    let PullRequestId { repository, number } = &kept.pull_request;
                    tracing::warn!(%repository, %number, %error, "when a forge last said something of a pull request could not be kept");
                }
            }
            Output::RemoveKnownContent(pull_request) => {
                if let Err(error) = context.stores().known_content().remove(&pull_request).await {
                    let PullRequestId { repository, number } = &pull_request;
                    tracing::warn!(%repository, %number, %error, "what a forge said of a pull request could not be removed");
                }
            }
            Output::SaveChangeMarks(marks) => {
                // Saved here, as a root of a forge is: in the order in which review said so.
                if let Err(error) = context.stores().change_marks().save(&marks).await {
                    tracing::warn!(change = %marks.change(), error = ?error, "the marks of a change could not be kept");
                }
            }
            Output::RemoveChangeMarks(change) => {
                if let Err(error) = context.stores().change_marks().remove(&change).await {
                    tracing::warn!(%change, error = ?error, "the marks of a change could not be removed");
                }
            }
            Output::LoadReviewLog { change } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let log = context.stores().review_logs().load(&change).await;
                    let log = log.map_err(|error| {
                        tracing::warn!(%change, %error, "what was written about a change could not be loaded");
                        ReviewLogNotLoaded
                    });
                    let log = log.map(|log| log.map(Box::new));
                    send(&messages, Input::ReviewLogLoaded { change, log });
                });
            }
            Output::SaveReviewLog(log) => {
                // Saved here, as a root of a forge is, and review hears of it before anything else: somebody waits.
                let saved = context.stores().review_logs().save(&log).await;
                let saved = saved.map_err(|error| {
                    tracing::warn!(change = %log.change(), %error, "what was written about a change could not be kept");
                    ReviewLogNotSaved
                });
                let change = log.change().clone();
                self.next.push_back(Input::ReviewLogSaved { change, saved });
            }
            Output::ReadDiff {
                change,
                range,
                most_bytes,
            } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let clones = context.clones();
                    let diff = clones.read_patch(&change.repository, &range, most_bytes);
                    let diff = diff.await.map_err(|error| {
                        tracing::warn!(%change, head = %range.head, ?error, "the diff of a review could not be read");
                        (*error).clone()
                    });
                    let read = Input::DiffRead {
                        change,
                        range,
                        diff,
                    };
                    send(&messages, read);
                });
            }
            Output::SaveDiff { change, diff } => {
                // On a task of its own, as it can be megabytes. Nobody has it removed: it counts as named by now.
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let saved = context.stores().kept_diffs().save(&diff).await;
                    let saved = saved.map_err(|error| {
                        tracing::warn!(%change, %error, "the diff of a review could not be kept");
                        DiffNotSaved
                    });
                    let state = diff.state().clone();
                    let saved = Input::DiffSaved {
                        change,
                        state,
                        saved,
                    };
                    send(&messages, saved);
                });
            }
            Output::ListDiffs => match context.stores().kept_diffs().list().await {
                Ok(diffs) => self.next.push_back(Input::DiffsListed { diffs }),
                Err(error) => {
                    tracing::warn!(%error, "it could not be read which diffs of reviews are kept");
                }
            },
            Output::RemoveDiff(state) => {
                if let Err(error) = context.stores().kept_diffs().remove(&state).await {
                    tracing::warn!(state = state.as_str(), %error, "a diff that no review names could not be removed");
                }
            }
            Output::ReviewLogNotOne { change, error } => {
                tracing::error!(%change, %error, "a review log would have become one that cannot be read, so it stays as it was");
            }
            Output::ListReviewLogs => {
                let logs = self.list_review_logs().await;
                self.next.push_back(logs);
            }
            Output::NoteReviewLogGone(log) => {
                if let Err(error) = context.stores().review_logs().note_gone(&log).await {
                    tracing::warn!(change = %log.change, %error, "it could not be kept that a change is gone or back");
                }
            }
            Output::EmptyReviewLog(change) => {
                if let Err(error) = context.stores().review_logs().empty(&change).await {
                    tracing::warn!(%change, %error, "what was written about a change could not be removed");
                }
            }
            Output::ReadFiles {
                change,
                range,
                files,
            } => {
                let context = Arc::clone(&self.context);
                let messages = self.messages.clone();
                tokio::spawn(async move {
                    let files = read_files(&*context, &change, &range, files).await;
                    send(
                        &messages,
                        Input::FilesRead {
                            change,
                            range,
                            files,
                        },
                    );
                });
            }
            Output::AnswerDraft { id, answer } => {
                if let Some((change, pending)) = self.drafts_pending.remove(&id) {
                    let changes = self.review.changes();
                    let log = changes.review_log(&change).map(|(log, _)| log);
                    let stands = |thread: &Thread| match log {
                        Some(log) => (log.stands(thread), log.reply_waits(thread)),
                        // It went with its change just now.
                        None => (Stands::NotSent, None),
                    };
                    let answer = drafts::answer(answer, stands);
                    // A client that went away takes no answer.
                    let _ = pending.send(DraftReply::reply(answer));
                }
            }
            Output::PublishChange {
                change,
                unread,
                update,
            } => {
                let name = wire::change_name(&change, unread);
                let revision = self.change_revisions.entry((change, unread)).or_default();
                *revision = revision.next();
                self.live
                    .changes
                    .publish(&name, *revision, wire::content_change(&update));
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
    fn change_snapshot(
        &self,
        change: &ChangeId,
        unread: ChangeHead,
    ) -> Option<Snapshot<ChangeContent>> {
        let content = self.review.content(change, unread)?;
        Some(Snapshot {
            run: self.run,
            revision: self
                .change_revisions
                .get(&(change.clone(), unread))
                .copied()
                .unwrap_or_default(),
            state: wire::content(&content),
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
    let mark = |mark: Result<Option<CommitId>, MarkError>| {
        mark.map(|mark| mark.map(|commit| commit.to_string()))
            .map_err(wire::mark_error)
    };
    match answer {
        Answer::Refreshed(refreshed) => {
            Reply::of::<Refresh>(refreshed.map_err(wire::refresh_error))
        }
        Answer::MarkedRead(marked) => Reply::of::<MarkRead>(
            marked
                .map(|MarkedRead { was, is }| api::MarkedRead {
                    was: was.map(|commit| commit.to_string()),
                    is: is.map(|commit| commit.to_string()),
                })
                .map_err(wire::mark_error),
        ),
        Answer::MarkedUnread(marked) => Reply::of::<MarkUnread>(mark(marked)),
        Answer::MarkedSeen(marked) => Reply::of::<MarkSeen>(
            marked
                .map(|replaced| replaced.map(wire::seen_mark))
                .map_err(wire::mark_seen_error),
        ),
        Answer::UnmarkedSeen(removed) => Reply::of::<UnmarkSeen>(
            removed
                .map(|removed| removed.map(wire::seen_mark))
                .map_err(wire::mark_error),
        ),
        Answer::MarkedViewed(before) => Reply::of::<MarkViewed>(
            before
                .map(wire::view_state)
                .map_err(wire::mark_viewed_error),
        ),
        Answer::UnmarkedViewed(before) => Reply::of::<UnmarkViewed>(
            before
                .map(wire::view_state)
                .map_err(wire::mark_viewed_error),
        ),
        Answer::PullRequestsChecked(checked) => {
            Reply::of::<CheckPullRequests>(Ok(checked.iter().map(wire::checked_branch).collect()))
        }
        Answer::ItemTextRead(read) => Reply::of::<ReadItemText>(wire::item_text(read)),
        Answer::CanMerge(answer) => {
            Reply::of::<api::CanMerge>(answer.map(wire::mergeable).map_err(wire::can_merge_error))
        }
        Answer::Merged(answer) => Reply::of::<api::Merge>(answer.map_err(wire::merge_error)),
    }
}

/// A head that review asked its clones for, and the read mark to count its commits from, when there is one.
struct Fetch {
    change: ChangeId,
    head: HeadToFetch,
    from: FetchFrom,
    count_from: BTreeSet<CommitId>,
}

/// Asks the clones for a head of a change, for what it changes and for its commits past the read mark,
/// and hands review the answer. A count that fails leaves the count out, and the head stays fetched.
///
/// Review decides on the error on top. What caused it is logged here, where it stops.
async fn fetch<C: ReviewContext>(
    context: Arc<C>,
    asked: Fetch,
    messages: mpsc::UnboundedSender<Message>,
) {
    let Fetch {
        change,
        head,
        from,
        count_from,
    } = asked;
    let clones = context.clones();
    let failed = |error: FetchError| Input::FetchFailed {
        change: change.clone(),
        which: head.which,
        against: head.base.clone(),
        head: head.head.clone(),
        error,
    };
    let with_its_base = |range| FetchedHead {
        range,
        base: BaseRead::Done,
    };
    let fetch = async || match from {
        FetchFrom::Anywhere => clones.fetch(&head).await,
        FetchFrom::WhereItIs => clones.fetch_again(&head).await.map(with_its_base),
        FetchFrom::TheCloneAlone => clones.held(&head).await.map(with_its_base),
    };
    let read = async |fetched: exn::Result<FetchedHead, FetchError>| {
        let FetchedHead { range, base } = fetched?;
        let diff = clones.read(&head.repository, &range).await;
        Ok::<_, exn::Exn<FetchError>>((range, base, diff))
    };
    let mut fetched = read(fetch().await).await;
    if let Ok((.., Err(error))) = &fetched
        && **error == ReadError::NotFetched
    {
        // The read found the clone spoiled, and the clone went out of the way: a new one is made now.
        fetched = read(fetch().await).await;
    }
    let input = match fetched {
        Ok((range, base, diff)) => match diff {
            Ok(diff) => {
                let counted = count(&*context, &change, &range.head, count_from).await;
                Input::Fetched {
                    change: change.clone(),
                    which: head.which,
                    against: head.base.clone(),
                    range,
                    base,
                    diff,
                    counted,
                }
            }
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

/// Has the clones fetch a head of a change that nobody looks at yet, and count its commits past the read mark.
async fn fetch_ahead<C: ReviewContext>(
    context: &C,
    change: ChangeId,
    head: &HeadToFetch,
    count_from: BTreeSet<CommitId>,
) -> Input {
    if let Err(error) = context.clones().fetch(head).await {
        tracing::warn!(%change, head = %head.head, ?error, "a head could not be fetched ahead");
        let head = head.head.clone();
        return Input::FetchAheadFailed { change, head };
    }
    let counted = count(context, &change, &head.head, count_from).await;
    Input::FetchedAhead {
        change,
        head: head.head.clone(),
        counted,
    }
}

/// How many commits `head` of `change` has past each of `count_from`, where its clone can count.
async fn count<C: ReviewContext>(
    context: &C,
    change: &ChangeId,
    head: &CommitId,
    count_from: BTreeSet<CommitId>,
) -> Vec<SinceMark> {
    let clones = context.clones();
    let mut counted = Vec::new();
    for mark in count_from {
        match clones.count(&change.repository, &mark, head).await {
            Ok(commits) => counted.push(SinceMark { mark, commits }),
            Err(error) => {
                tracing::warn!(%change, %head, ?error, "the commits past a read mark or a verdict could not be counted");
            }
        }
    }
    counted
}

/// Hands `input` to review. It may be gone by now, and then nobody waits for it.
fn send(messages: &mpsc::WeakUnboundedSender<Message>, input: Input) {
    if let Some(messages) = messages.upgrade() {
        let _ = messages.send(Message::Input(input));
    }
}

/// Reads `files` of `change` one after the other, each at the base or at the head of `range`.
async fn read_files<C: ReviewContext>(
    context: &C,
    change: &ChangeId,
    range: &CommitRange,
    files: BTreeSet<FileOf>,
) -> FilesRead {
    let (clones, repository) = (context.clones(), &change.repository);
    let mut read = FilesRead::new();
    for file in files {
        let text = match &file {
            FileOf::Base { path } => clones.file_at_base(repository, range, path).await,
            FileOf::Head { path } => clones.file(repository, &range.head, path).await,
        };
        let text = text.map_err(|error| {
            tracing::warn!(%change, head = %range.head, ?error, "a file with threads could not be read");
            (*error).clone()
        });
        read.insert(file, text);
    }
    read
}

/// What is new in `files` since `change` was as `seen` has it. `None` when its clone cannot say what it was then.
async fn what_is_new<C: ReviewContext>(
    context: &C,
    change: &ChangeId,
    seen: &CommitRange,
    files: Arc<FilesAtHead>,
) -> Option<NewSince> {
    let read = context.clones().read(&change.repository, seen).await;
    let seen_then = read
        .inspect_err(|error| {
            tracing::warn!(repository = %change.repository, head = %seen.head, ?error, "what I have seen of a change could not be read, so all of it is new");
        })
        .ok()?;
    // On a thread of its own: two diffs of a large file can take seconds.
    let compared = tokio::task::spawn_blocking(move || files.new_since(&seen_then)).await;
    compared
        .inspect_err(|error| tracing::error!(%error, "what is new in a change was not worked out"))
        .ok()?
}

/// How many commits the clone of `repository` has from the one end of `range` to the other, for which it has to hold both.
/// It reads no file.
async fn look_for_commits<C: ReviewContext>(
    context: &C,
    repository: &Repository,
    range: &CommitRange,
) -> Result<CommitsSince, ReadError> {
    let clones = context.clones();
    let counted = clones.count(repository, &range.base, &range.head).await;
    counted.map_err(|error| {
        tracing::warn!(%repository, head = %range.head, ?error, "what I have seen or read of a change is not in the clone");
        (*error).clone()
    })
}

/// What a forge is asked while someone waits: the branches, and the number of the one who waits.
struct Asked {
    id: Ticket,
    host: ForgeHost,
    branches: Vec<ChangeId>,
}

/// Asks a forge what was merged from some branches, and hands review the answer.
///
/// Someone waits for it: after [`ReviewServer::MERGED_AT_LIMIT`] review hears that there is no answer. The question
/// stays with the forge, and review hears its answer too when it comes after all.
/// It holds no handle of review while it waits: a forge that never answers does not keep review running.
async fn ask_merged_from<C: ReviewContext>(
    context: Arc<C>,
    question: Asked,
    messages: mpsc::WeakUnboundedSender<Message>,
) {
    let Asked { id, host, branches } = question;
    let hand_over = |answer: Result<Vec<MergedBranch>, FeedError>| {
        if let Some(messages) = messages.upgrade() {
            // Review may be gone by now, and then nobody waits for the answer.
            let _ = messages.send(Message::Input(Input::MergedFromAnswered {
                id,
                host: host.clone(),
                branches: branches.clone(),
                answer,
            }));
        }
    };
    let Some(forge) = context.forges().get(&host) else {
        return hand_over(Err(FeedError::Unreachable {
            reason: "it is no forge of this machine".into(),
        }));
    };
    let mut asked = std::pin::pin!(forge.source.merged_from(branches.clone()));
    let limit = ReviewServer::MERGED_AT_LIMIT;
    let answered = match tokio::time::timeout(limit, &mut asked).await {
        Ok(answered) => answered,
        Err(_) => {
            hand_over(Err(FeedError::Unreachable {
                reason: format!("it did not answer within {} seconds", limit.as_secs()),
            }));
            asked.await
        }
    };
    hand_over(answered.map_err(|error| {
        tracing::warn!(%host, error = ?error, "a forge did not say what was merged from some branches");
        (*error).clone()
    }));
}

/// What a forge is asked while someone waits: what has `number`, and the number of the one who waits.
struct LookUp {
    id: Ticket,
    host: ForgeHost,
    number: ItemNumber,
    repositories: Vec<Repository>,
}

/// Asks a forge what has a number, and hands review the answer, or that there was none in time.
async fn ask_items<C: ReviewContext>(
    context: Arc<C>,
    question: LookUp,
    messages: mpsc::WeakUnboundedSender<Message>,
) {
    let LookUp {
        id,
        host,
        number,
        repositories,
    } = question;
    let limit = ReviewServer::MERGED_AT_LIMIT;
    let answer = match context.forges().get(&host) {
        None => Err(FeedError::Unreachable {
            reason: "it is no forge of this machine".into(),
        }),
        Some(forge) => {
            let asked = forge.source.items(number, repositories.clone());
            match tokio::time::timeout(limit, asked).await {
                Ok(answered) => answered.map_err(|error| {
                    tracing::warn!(%host, error = ?error, "a forge did not say what has a number");
                    (*error).clone()
                }),
                Err(_) => Err(FeedError::Unreachable {
                    reason: format!("it did not answer within {} seconds", limit.as_secs()),
                }),
            }
        }
    };
    if let Some(messages) = messages.upgrade() {
        // Review may be gone by now, and then nobody waits for the answer.
        let _ = messages.send(Message::Input(Input::ItemsAnswered {
            id,
            host,
            repositories,
            answer,
        }));
    }
}

/// The titles that have `words` on the forge of `host`, or that there was no answer in time.
async fn ask_titles<C: ReviewContext>(
    context: &C,
    host: &ForgeHost,
    words: TitleWords,
    repositories: Vec<Repository>,
) -> Result<FoundTitles, FeedError> {
    let limit = ReviewServer::MERGED_AT_LIMIT;
    let Some(forge) = context.forges().get(host) else {
        return Err(FeedError::Unreachable {
            reason: "it is no forge of this machine".into(),
        });
    };
    let asked = forge.source.titles(words, repositories);
    match tokio::time::timeout(limit, asked).await {
        Ok(answered) => answered.map_err(|error| {
            tracing::warn!(%host, error = ?error, "a forge did not say which titles have some words");
            (*error).clone()
        }),
        Err(_) => Err(FeedError::Unreachable {
            reason: format!("it did not answer within {} seconds", limit.as_secs()),
        }),
    }
}

/// What a forge is asked while someone waits: the text of `number`, and the number of the one who waits.
struct ReadText {
    id: Ticket,
    host: ForgeHost,
    repository: Repository,
    number: ItemNumber,
}

/// Asks a forge for a text, and hands review the answer, or that there was none in time.
async fn ask_item_text<C: ReviewContext>(
    context: Arc<C>,
    question: ReadText,
    messages: mpsc::WeakUnboundedSender<Message>,
) {
    let ReadText {
        id,
        host,
        repository,
        number,
    } = question;
    let limit = ReviewServer::MERGED_AT_LIMIT;
    let answer = match context.forges().get(&host) {
        None => Err(FeedError::Unreachable {
            reason: "it is no forge of this machine".into(),
        }),
        Some(forge) => {
            let asked = forge.source.item_text(number, repository.clone());
            match tokio::time::timeout(limit, asked).await {
                Ok(answered) => answered.map_err(|error| {
                    tracing::warn!(%host, error = ?error, "a forge did not say the text of a number");
                    (*error).clone()
                }),
                Err(_) => Err(FeedError::Unreachable {
                    reason: format!("it did not answer within {} seconds", limit.as_secs()),
                }),
            }
        }
    };
    if let Some(messages) = messages.upgrade() {
        // Review may be gone by now, and then nobody waits for the answer.
        let _ = messages.send(Message::Input(Input::ItemTextAnswered {
            id,
            repository,
            number,
            answer,
        }));
    }
}

/// Whether the forge of `host` can merge `pull_request`. One that takes longer than the limit gave no answer.
async fn ask_mergeable<C: ReviewContext>(
    context: &C,
    host: &ForgeHost,
    pull_request: PullRequestId,
) -> Result<Mergeable, MergeableError> {
    let merging = context.merging(host).ok_or(MergeableError::CannotMerge)?;
    let limit = ReviewServer::MERGED_AT_LIMIT;
    let answer = tokio::time::timeout(limit, merging.mergeable(pull_request)).await;
    answer.unwrap_or_else(|_| {
        Err(MergeableError::NotAnswered {
            error: FeedError::Unreachable {
                reason: format!("it did not answer within {} seconds", limit.as_secs()),
            },
        })
    })
}

/// Has the forge of `host` merge `pull_request`.
async fn merge<C: ReviewContext>(
    context: &C,
    host: &ForgeHost,
    pull_request: PullRequestId,
    what: MergeWhat,
) -> MergeEnded {
    match context.merging(host) {
        Some(merging) => merging.merge(pull_request, what).await,
        None => Err(NotMerged::CannotMerge).into(),
    }
}

/// What the forge of `host` says of `pull_request` in full. One that takes longer than the limit gave no answer.
async fn read_content<C: ReviewContext>(
    context: &C,
    host: &ForgeHost,
    pull_request: PullRequestId,
) -> Result<ForgeContent, ContentError> {
    let limit = ReviewServer::CONTENT_LIMIT;
    let no_answer = |reason: String| ContentError::NotAnswered {
        error: FeedError::Unreachable { reason },
    };
    let Some(forge) = context.forges().get(host) else {
        return Err(no_answer("it is no forge of this machine".into()));
    };
    match tokio::time::timeout(limit, forge.source.content(pull_request)).await {
        Ok(answered) => answered.map_err(|error| {
            tracing::warn!(%host, error = ?error, "a forge did not say what a pull request says in full");
            (*error).clone()
        }),
        Err(_) => Err(no_answer(format!(
            "it did not answer within {} seconds",
            limit.as_secs()
        ))),
    }
}

/// Hands the task what the source of rows `source` states, each time it does, until review is gone.
async fn follow_rows<C: ReviewContext>(
    context: Arc<C>,
    source: SourceId,
    messages: mpsc::UnboundedSender<Message>,
    _closing: [Closing; 3],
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

/// Hands review every delivery of the forge of `host`, every failure, and what it was asked, until review is gone.
async fn follow_forge<C: ReviewContext>(
    context: Arc<C>,
    host: ForgeHost,
    messages: mpsc::UnboundedSender<Message>,
    _closing: [Closing; 3],
) {
    let Some(forge) = context.forges().get(&host) else {
        return;
    };
    loop {
        let input = match forge.source.next().await {
            Ok(FeedNews::PullRequests(delivery)) => Input::Delivered(delivery),
            Ok(FeedNews::Merges(found)) => Input::MergesFound(found),
            Ok(FeedNews::Asked(asked)) => Input::ForgeAsked(asked),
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

    /// A handle of review, and what its task would take.
    fn handle() -> (ReviewServer, mpsc::UnboundedReceiver<Message>) {
        let (messages, task) = mpsc::unbounded_channel();
        let live = Arc::new(Live {
            snapshot: Mutex::new(Snapshot {
                run: RunId::from_random_bits(1),
                revision: Revision::INITIAL,
                state: Inbox::default(),
            }),
            publisher: Publisher::new(),
            changes: SubjectPublisher::new(),
            inboxes: SubjectPublisher::new(),
        });
        let (_, looks) = watch::channel(Looks::default());
        let review = ReviewServer {
            messages,
            live,
            looks,
        };
        (review, task)
    }

    #[tokio::test]
    async fn whoever_waits_to_hear_of_a_merge_when_review_ends_hears_that_it_is_gone() {
        let (review, mut task) = handle();
        let change = ChangeId {
            repository: "example.com/acme/widgets".parse().expect("a repository"),
            branch: komrade_review::BranchName::new("feature/one").expect("a branch"),
        };
        let commit = CommitId::new(&"1".repeat(40)).expect("a commit");
        let asked = tokio::spawn(async move { review.merged_at(change, commit).await });

        let taken = task.recv().await;
        assert!(matches!(taken, Some(Message::MergedAt(..))));
        drop((taken, task));

        assert_eq!(asked.await.expect("the question ends"), None);
    }

    #[tokio::test]
    async fn review_whose_task_is_gone_answers_an_operation_and_a_follower_as_unavailable() {
        let (review, task) = handle();
        drop(task);

        let reply = review
            .carry_out(Actor::Me, ReviewOperation::Refresh(Refresh::default()))
            .await;
        let change = ChangeName {
            repository: "example.com/acme/widgets".parse().expect("a repository"),
            branch: "feature/one".to_owned(),
            unread: api::Unread::Pushed,
        };
        let snapshot = SubjectServer::snapshot(&review, &change).await;

        assert_eq!(reply, Reply::unavailable());
        assert_eq!(
            *snapshot.expect_err("no task to ask"),
            SubjectSnapshotError::Unavailable
        );
    }
}
