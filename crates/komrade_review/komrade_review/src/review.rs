//! Review as one state machine: everything that happens goes in through [`Review::handle`], and what follows comes out.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use komrade_kernel::Repository;

use crate::change::ChangeId;
use crate::changes::KnownChanges;
use crate::checkout::{BranchesStated, StatedBranches};
use crate::commits::{ChangeDiff, CommitRange, HeadToFetch};
use crate::content::{ChangeContent, ChangeSummary, ChangeUpdate};
use crate::contracts::{FeedError, FetchError};
use crate::event::{ChangeHead, ReviewEvent};
use crate::files::{ChangeFiles, FilesAtHead};
use crate::forge::KnownPullRequests;
use crate::pull_request::{Delivery, PullRequestId, PullRequestSummary};
use crate::request::{Answer, RefreshError, Request, RequestId};
use crate::source::{Source, SourceStatus};
use crate::vocabulary::{CommitId, ForgeHost, SourceId, Timestamp};

/// What review is set up with: its forges, each with what it is called, and how much it keeps.
#[derive(Debug, Clone)]
pub struct ReviewConfig {
    forges: BTreeMap<ForgeHost, String>,
    kept_changes: usize,
}

impl ReviewConfig {
    /// Of how many changes review keeps the commits and the files after their last follower left,
    /// until someone sets it.
    pub const KEPT_CHANGES: usize = 16;

    /// Review with a forge for each of these hosts, each under its title.
    pub fn new(forges: impl IntoIterator<Item = (ForgeHost, String)>) -> Self {
        Self {
            forges: forges.into_iter().collect(),
            kept_changes: Self::KEPT_CHANGES,
        }
    }

    /// The same, keeping the commits and the files of `changes` changes that nobody follows any more:
    /// the ones that were looked at last. A change that is looked at again is then there at once.
    #[must_use]
    pub fn keeping(mut self, changes: usize) -> Self {
        self.kept_changes = changes;
        self
    }
}

/// Review with no forge, which keeps as much as [`ReviewConfig::KEPT_CHANGES`] says.
impl Default for ReviewConfig {
    fn default() -> Self {
        Self::new([])
    }
}

/// Something that happened, which review takes.
///
/// Each input that brings state brings the whole of what its source knows, so taking one twice changes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A source of checkouts stated the branches that its checkouts have: every one, as they were at one moment.
    /// A set that is older than the one review holds of that source is left out.
    BranchesStated {
        source: SourceId,
        stated: BranchesStated,
    },
    /// What a store kept of the forges in a run before: every root, once, when review starts.
    /// A root is taken for a forge that has said nothing in this run. A root of a forge that has, and one of a host
    /// that has no forge here, are left out.
    KnownPullRequestsLoaded { known: Vec<KnownPullRequests> },
    /// A feed brought every open pull request that concerns me on its forge.
    Delivered(Delivery),
    /// The feed of the forge of `host` could not ask it.
    FeedFailed { host: ForgeHost, error: FeedError },
    /// How many follow the live stream of review now.
    FollowersChanged { followers: u32 },
    /// How many follow the stream of one change now: the clients that look at it.
    ChangeFollowersChanged { change: ChangeId, followers: u32 },
    /// Review's clones have a head that review asked for, and read it: the commits of `range` and what they change.
    Fetched {
        change: ChangeId,
        range: CommitRange,
        diff: ChangeDiff,
    },
    /// Review's clones do not have the head `head` that review asked for, and why.
    FetchFailed {
        change: ChangeId,
        head: CommitId,
        error: FetchError,
    },
    /// A client asks something, under a number that its answer names.
    Requested { id: RequestId, request: Request },
}

/// What the edge does, in order, after an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Ask the feed of the forge of `host` to bring itself up to date at once.
    AskNow { host: ForgeHost },
    /// Someone follows review: every feed works.
    FeedsWork,
    /// Nobody follows review: every feed rests.
    FeedsRest,
    /// Hand the feed of the forge of `host` the pull requests of that forge that someone looks at:
    /// the whole set, which replaces the one it was handed before.
    LookAt {
        host: ForgeHost,
        pull_requests: Vec<PullRequestId>,
    },
    /// Ask review's clones for the commits and the diff of one head of `change`, fetching it when it is not there,
    /// and hand the answer back as [`Input::Fetched`] or [`Input::FetchFailed`].
    Fetch { change: ChangeId, head: HeadToFetch },
    /// Keep this root in place of the one that is kept of its forge: what the forge last said, whole,
    /// and how the last question to it ended. The next run starts from it.
    SaveKnownPullRequests(KnownPullRequests),
    /// Send what became of one change to the followers of that change.
    PublishChange {
        change: ChangeId,
        update: ChangeUpdate,
    },
    /// Hand on an event, to whoever hears review.
    Emit(ReviewEvent),
    /// Answer the request of that number.
    Answer { id: RequestId, answer: Answer },
}

/// Review: the changes it knows, with what its forges deliver of each, and how they are stacked.
///
/// A change is known while a checkout has its branch, or a forge has an open pull request of it:
/// a source of checkouts states the branches that its checkouts have, and a forge delivers its pull requests.
/// Review holds one set of changes, worked out from what it holds of both, so the same input twice leaves it as it is.
/// It says what happened to each change as an [event](ReviewEvent), and knows nothing of who shows them:
/// it has no row, no group and no inbox.
///
/// What a forge last said outlives the run: review says when to keep it, each time a forge delivers and each time
/// the answer to a question changes how current it is, and starts from what was kept.
/// What a source of checkouts states is not kept: a source states it again.
///
/// A client looks at a change by following it, and review says what [became](ChangeUpdate) of each followed change,
/// and tells each forge which of its pull requests someone looks at.
/// While a change with a pull request is followed, review asks its clones for the head of that pull request:
/// when the change gets its first follower, and when its head moves.
/// It keeps what they read after the last follower left, for as many changes as its configuration says.
///
/// It reads no clock, sets no timer and asks nobody: the edge hands it what happened at `now`,
/// and carries out what [`handle`](Self::handle) returns.
#[derive(Debug, Clone)]
pub struct Review {
    config: ReviewConfig,
    /// The branches that the checkouts of each source have, as the source last stated them.
    stated: BTreeMap<SourceId, StatedBranches>,
    /// What each forge last said, by its host. A host has a forge when it has a key here.
    known: BTreeMap<ForgeHost, KnownPullRequests>,
    /// How current each forge is, as the last event about it said.
    statuses: BTreeMap<ForgeHost, SourceStatus>,
    followers: u32,
    /// How many follow each change that anyone follows.
    change_followers: BTreeMap<ChangeId, u32>,
    /// The pull requests that the feed of each forge was last told someone looks at.
    looked_at: BTreeMap<ForgeHost, BTreeSet<PullRequestId>>,
    /// The changes review knows: what its events are about.
    changes: KnownChanges,
    /// What each known change is now.
    contents: BTreeMap<ChangeId, ChangeContent>,
    /// How the commits and the files stand of each change that review asked its clones about.
    /// A change that is not here has none: nobody followed it while it had a pull request.
    files: BTreeMap<ChangeId, ChangeFiles>,
    /// The changes whose files are held and that nobody follows any more, the one that was let go last at the end.
    let_go: VecDeque<ChangeId>,
}

/// What review knows of its changes, to read: a view that changes nothing.
///
/// It is what whoever hears an event reads the rest from: an event says that something happened to a change.
#[derive(Debug, Clone, Copy)]
pub struct Changes<'a> {
    review: &'a Review,
}

impl<'a> Changes<'a> {
    /// Every change review knows, by its repository and then by its branch.
    pub fn ids(self) -> impl Iterator<Item = &'a ChangeId> {
        self.review.changes.iter().map(|(change, _)| change)
    }

    /// What review knows of `change`: its base, its pull request, its place in its stack and its forge.
    /// `None` for a change that review does not know.
    pub fn summary(self, change: &ChangeId) -> Option<&'a ChangeSummary> {
        self.review
            .contents
            .get(change)
            .map(|content| &content.summary)
    }

    /// The changes that `change` is stacked on, the nearest first.
    pub fn below(self, change: &ChangeId) -> Vec<&'a ChangeId> {
        self.review.changes.below(change)
    }

    /// The changes that are stacked on `change` itself:
    /// by the number of their pull request, and the ones without after them, by branch.
    pub fn stacked_on(self, change: &ChangeId) -> Vec<&'a ChangeId> {
        self.review.changes.stacked_on(change)
    }

    /// Each forge, by its host, with how current what it said is.
    pub fn forges(self) -> impl Iterator<Item = Source> + 'a {
        let review = self.review;
        review
            .known
            .iter()
            .map(|(host, known)| review.forge_source(host, known))
    }
}

impl Review {
    /// Review before anything happened: no source said anything, so no change is known,
    /// and nobody follows, so every feed rests.
    pub fn new(config: ReviewConfig) -> Self {
        let known: BTreeMap<ForgeHost, KnownPullRequests> = config
            .forges
            .keys()
            .map(|host| (host.clone(), KnownPullRequests::waiting(host.clone())))
            .collect();
        Self {
            stated: BTreeMap::new(),
            statuses: known
                .iter()
                .map(|(host, known)| (host.clone(), known.status().clone()))
                .collect(),
            known,
            config,
            followers: 0,
            change_followers: BTreeMap::new(),
            looked_at: BTreeMap::new(),
            changes: KnownChanges::default(),
            contents: BTreeMap::new(),
            files: BTreeMap::new(),
            let_go: VecDeque::new(),
        }
    }

    /// Takes one thing that happened at `now`, and returns what should happen, in order.
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Output> {
        let mut outputs = Vec::new();
        match input {
            Input::BranchesStated { source, stated } => {
                self.stated.entry(source).or_default().stated(stated);
            }
            Input::KnownPullRequestsLoaded { known } => {
                for kept in known {
                    if let Some(held) = self.known.get_mut(kept.host())
                        && *held.status() == SourceStatus::Waiting
                    {
                        *held = kept;
                    }
                }
            }
            Input::Delivered(Delivery {
                host,
                pull_requests,
            }) => {
                self.told_by(&host, &mut outputs, |known| {
                    known.delivered(pull_requests, now);
                });
            }
            Input::FeedFailed { host, error } => {
                self.told_by(&host, &mut outputs, |known| known.failed(error, now));
            }
            Input::FollowersChanged { followers } => {
                if (self.followers > 0) != (followers > 0) {
                    outputs.push(if followers > 0 {
                        Output::FeedsWork
                    } else {
                        Output::FeedsRest
                    });
                }
                self.followers = followers;
            }
            Input::ChangeFollowersChanged { change, followers } => {
                self.followed_by(change, followers);
            }
            Input::Fetched {
                change,
                range,
                diff,
            } => {
                let head = range.head.clone();
                let files = match FilesAtHead::read(range, diff) {
                    Some(files) => ChangeFiles::Ready(Arc::new(files)),
                    // What the clone wrote is no diff that review reads.
                    None => ChangeFiles::Unavailable {
                        head: head.clone(),
                        error: FetchError::Failed,
                    },
                };
                self.fetched(&change, &head, files);
            }
            Input::FetchFailed {
                change,
                head,
                error,
            } => {
                let files = ChangeFiles::Unavailable {
                    head: head.clone(),
                    error,
                };
                self.fetched(&change, &head, files);
            }
            Input::Requested { id, request } => {
                let answer = match request {
                    Request::Refresh { repository } => {
                        let refreshed = self.refresh(repository.clone(), &mut outputs);
                        if refreshed.is_ok() {
                            self.ask_again_for_missing_files(repository.as_ref());
                        }
                        Answer::Refreshed(refreshed)
                    }
                };
                outputs.push(Output::Answer { id, answer });
            }
        }
        self.follow_up(&mut outputs);
        outputs
    }

    /// What review knows of its changes, to read.
    pub fn changes(&self) -> Changes<'_> {
        Changes { review: self }
    }

    /// What `change` is now, or `None` when review does not know it:
    /// no checkout has its branch, and no forge an open pull request of it.
    pub fn content(&self, change: &ChangeId) -> Option<&ChangeContent> {
        self.contents.get(change)
    }

    /// The forge of `host` said something, which `take` takes into what review holds of it.
    /// What is held is kept when that changed it. A host that has no forge here said nothing.
    fn told_by(
        &mut self,
        host: &ForgeHost,
        outputs: &mut Vec<Output>,
        take: impl FnOnce(&mut KnownPullRequests),
    ) {
        let Some(known) = self.known.get_mut(host) else {
            return;
        };
        let before = known.clone();
        take(known);
        if *known != before {
            outputs.push(Output::SaveKnownPullRequests(known.clone()));
        }
    }

    /// `change` has `followers` followers now.
    ///
    /// Someone who starts to look at a change whose commits were not there has them asked for again.
    /// A change that nobody follows any more keeps its files, until too many others were let go after it.
    fn followed_by(&mut self, change: ChangeId, followers: u32) {
        let was_followed = self.change_followers.contains_key(&change);
        if followers > 0 {
            if !was_followed {
                self.let_go.retain(|held| *held != change);
                if matches!(
                    self.files.get(&change),
                    Some(ChangeFiles::Unavailable { .. })
                ) {
                    self.files.remove(&change);
                }
            }
            self.change_followers.insert(change, followers);
            return;
        }
        self.change_followers.remove(&change);
        if was_followed && self.files.contains_key(&change) {
            self.let_go.push_back(change);
            while self.let_go.len() > self.config.kept_changes {
                if let Some(oldest) = self.let_go.pop_front() {
                    self.files.remove(&oldest);
                }
            }
        }
    }

    /// The clones answered about the head `head` of `change`.
    /// An answer about another head than the one review waits for came too late, and is left out.
    fn fetched(&mut self, change: &ChangeId, head: &CommitId, files: ChangeFiles) {
        let waited_for = matches!(
            self.files.get(change),
            Some(ChangeFiles::Fetching { head: asked }) if asked == head
        );
        if waited_for {
            self.files.insert(change.clone(), files);
        }
    }

    /// The forge of the repository, or every forge, is asked now.
    /// A repository is known while review knows a change of it, and one whose host has no forge asks nobody.
    fn refresh(
        &self,
        repository: Option<Repository>,
        outputs: &mut Vec<Output>,
    ) -> Result<(), RefreshError> {
        let hosts: Vec<ForgeHost> = match repository {
            Some(repository) => {
                let known = self
                    .changes
                    .iter()
                    .any(|(change, _)| change.repository == repository);
                if !known {
                    return Err(RefreshError::UnknownRepository { repository });
                }
                let host = ForgeHost::of(&repository);
                self.known
                    .contains_key(&host)
                    .then_some(host)
                    .into_iter()
                    .collect()
            }
            None => self.known.keys().cloned().collect(),
        };
        outputs.extend(hosts.into_iter().map(|host| Output::AskNow { host }));
        Ok(())
    }

    /// The files that are not there of the followed changes of `repository`, or of every one, are asked for again.
    fn ask_again_for_missing_files(&mut self, repository: Option<&Repository>) {
        let followers = &self.change_followers;
        self.files.retain(|change, files| {
            let asked = repository.is_none_or(|repository| change.repository == *repository);
            let missing = matches!(files, ChangeFiles::Unavailable { .. });
            !(asked && missing && followers.contains_key(change))
        });
    }

    /// Works out the changes that are known now, says what became of the followed ones,
    /// and says what happened as events.
    fn follow_up(&mut self, outputs: &mut Vec<Output>) {
        let changes = KnownChanges::new(
            self.known
                .values()
                .flat_map(KnownPullRequests::pull_requests),
            self.stated.values().flat_map(StatedBranches::iter),
        );
        let before = std::mem::replace(&mut self.changes, changes);
        self.follow_up_changes(outputs);
        self.follow_up_looks(outputs);
        let mut events = events(&before, &self.changes);
        events.extend(self.forge_status_events());
        outputs.extend(events.into_iter().map(Output::Emit));
    }

    /// An event for each forge that is not as current as the last event about it said, and holds what they say.
    fn forge_status_events(&mut self) -> Vec<ReviewEvent> {
        let mut events = Vec::new();
        for (host, known) in &self.known {
            if self.statuses.get(host) != Some(known.status()) {
                self.statuses.insert(host.clone(), known.status().clone());
                events.push(ReviewEvent::ForgeStatusChanged {
                    host: host.clone(),
                    status: known.status().clone(),
                });
            }
        }
        events
    }

    /// Asks for the head of each followed change that review does not hold, says what became of each change that
    /// someone follows, part by part, and holds what every change is now.
    fn follow_up_changes(&mut self, outputs: &mut Vec<Output>) {
        let mut contents = self.contents();
        for change in self.change_followers.keys() {
            let Some(content) = contents.get_mut(change) else {
                continue;
            };
            let Some(wanted) = head_to_fetch(change, &content.summary) else {
                // Without a pull request no forge names a head, and what was read of one is of no use.
                self.files.remove(change);
                content.files = ChangeFiles::NoPullRequest;
                continue;
            };
            if content.files.head() != Some(&wanted.head) {
                content.files = ChangeFiles::Fetching {
                    head: wanted.head.clone(),
                };
                self.files.insert(change.clone(), content.files.clone());
                outputs.push(Output::Fetch {
                    change: change.clone(),
                    head: wanted,
                });
            }
        }
        let before = std::mem::replace(&mut self.contents, contents);
        for change in self.change_followers.keys() {
            let (was, now) = (before.get(change), self.contents.get(change));
            let mut say = |update| {
                outputs.push(Output::PublishChange {
                    change: change.clone(),
                    update,
                });
            };
            match now {
                Some(now) => {
                    if was.map(|was| &was.summary) != Some(&now.summary) {
                        say(ChangeUpdate::Summary(Box::new(now.summary.clone())));
                    }
                    if was.map(|was| &was.files) != Some(&now.files) {
                        say(ChangeUpdate::Files(now.files.clone()));
                    }
                }
                None if was.is_some() => say(ChangeUpdate::Left),
                None => {}
            }
        }
    }

    /// Hands each forge the pull requests of the followed changes, when they are not the ones it was handed last.
    fn follow_up_looks(&mut self, outputs: &mut Vec<Output>) {
        for host in self.known.keys() {
            let followed: BTreeSet<PullRequestId> = self
                .change_followers
                .keys()
                .filter(|change| ForgeHost::of(&change.repository) == *host)
                .filter_map(|change| self.contents.get(change)?.summary.pull_request.as_ref())
                .map(PullRequestSummary::id)
                .collect();
            let held = self.looked_at.entry(host.clone()).or_default();
            if *held == followed {
                continue;
            }
            outputs.push(Output::LookAt {
                host: host.clone(),
                pull_requests: followed.iter().cloned().collect(),
            });
            *held = followed;
        }
    }

    /// What each known change is now.
    fn contents(&self) -> BTreeMap<ChangeId, ChangeContent> {
        self.changes
            .iter()
            .map(|(change, known)| {
                let host = ForgeHost::of(&change.repository);
                let forge = self
                    .known
                    .get(&host)
                    .map(|known| self.forge_source(&host, known));
                let summary = ChangeSummary {
                    base: known.base.clone(),
                    pull_request: known.pull_request.clone(),
                    stack: self.changes.place(change),
                    forge,
                };
                let files = self.files.get(change).cloned().unwrap_or_default();
                (change.clone(), ChangeContent { summary, files })
            })
            .collect()
    }

    /// The forge of `host` as a source, with what it is called and how current it is.
    fn forge_source(&self, host: &ForgeHost, known: &KnownPullRequests) -> Source {
        Source {
            id: SourceId::new(host.as_str()),
            title: self.config.forges.get(host).cloned().unwrap_or_default(),
            status: known.status().clone(),
        }
    }
}

/// The head that review's clones are asked for of `change`: the one of its pull request, with where git finds it
/// and the branch it merges into. `None` for a change with no pull request.
fn head_to_fetch(change: &ChangeId, summary: &ChangeSummary) -> Option<HeadToFetch> {
    let pull_request = summary.pull_request.as_ref()?;
    Some(HeadToFetch {
        repository: change.repository.clone(),
        source: pull_request.fetch.clone(),
        head: pull_request.head_commit.clone(),
        base: pull_request.base.clone(),
    })
}

/// What happened between the changes that were known before and the ones that are known now.
fn events(before: &KnownChanges, after: &KnownChanges) -> Vec<ReviewEvent> {
    let mut events = Vec::new();
    for (id, now) in after.iter() {
        let Some(was) = before.get(id) else {
            events.push(ReviewEvent::ChangeAppeared { change: id.clone() });
            continue;
        };
        if let (Some(was), Some(now)) = (&was.pull_request, &now.pull_request)
            && was.head_commit != now.head_commit
        {
            events.push(ReviewEvent::ChangeMoved {
                change: id.clone(),
                head: ChangeHead::Pushed,
                commit: now.head_commit.clone(),
                at: now.updated_at,
            });
        }
        if was.pull_request != now.pull_request {
            events.push(ReviewEvent::PullRequestChanged {
                change: id.clone(),
                pull_request: now.pull_request.as_ref().map(|pr| pr.number),
                at: now.pull_request.as_ref().map(|pr| pr.updated_at),
            });
        }
        if was.base != now.base {
            events.push(ReviewEvent::BaseChanged {
                change: id.clone(),
                base: now.base.clone(),
            });
        }
    }
    for (id, _) in before.iter().filter(|(id, _)| after.get(id).is_none()) {
        events.push(ReviewEvent::ChangeLeft { change: id.clone() });
    }
    events
}
