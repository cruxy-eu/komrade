//! Review as one state machine: everything that happens goes in through [`Review::handle`], and what follows comes out.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::Repository;

use crate::change::ChangeId;
use crate::content::{ChangeContent, ChangeSummary, ChangeUpdate};
use crate::contracts::FeedError;
use crate::event::ReviewEvent;
use crate::forge::KnownPullRequests;
use crate::inbox::{Inbox, Row};
use crate::pull_request::{Delivery, PullRequestId, PullRequestSummary};
use crate::request::{Answer, RefreshError, Request, RequestId};
use crate::row::{Attachment, RowsStated, StatedRows};
use crate::source::{Source, SourceStatus};
use crate::stack::Branches;
use crate::vocabulary::{ForgeHost, SourceId, Timestamp};

/// What review is set up with: its sources, each with what it is called.
#[derive(Debug, Clone, Default)]
pub struct ReviewConfig {
    row_sources: BTreeMap<SourceId, String>,
    forges: BTreeMap<ForgeHost, String>,
}

impl ReviewConfig {
    /// Review with these sources of rows, and a forge for each of these hosts, each under its title.
    pub fn new(
        row_sources: impl IntoIterator<Item = (SourceId, String)>,
        forges: impl IntoIterator<Item = (ForgeHost, String)>,
    ) -> Self {
        Self {
            row_sources: row_sources.into_iter().collect(),
            forges: forges.into_iter().collect(),
        }
    }
}

/// Something that happened, which review takes.
///
/// Each input that brings state brings the whole of what its source knows, so taking one twice changes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A source stated its rows: every one it has to show, as they were at one moment.
    /// A set that is older than the one review holds of that source is left out.
    RowsStated {
        source: SourceId,
        stated: RowsStated,
    },
    /// A feed brought every open pull request that concerns me on its forge.
    Delivered(Delivery),
    /// The feed of the forge of `host` could not ask it.
    FeedFailed { host: ForgeHost, error: FeedError },
    /// How many follow the live stream of review now.
    FollowersChanged { followers: u32 },
    /// How many follow the stream of one change now: the clients that look at it.
    ChangeFollowersChanged { change: ChangeId, followers: u32 },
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
    /// Send the inbox, as it is now, to the followers.
    Publish(Inbox),
    /// Send what became of one change to the followers of that change.
    PublishChange {
        change: ChangeId,
        update: ChangeUpdate,
    },
    /// Hand on an event.
    Emit(ReviewEvent),
    /// Answer the request of that number.
    Answer { id: RequestId, answer: Answer },
}

/// Review: the rows its sources state, the pull requests its forges deliver, and the inbox they make.
///
/// A source states rows, and review shows them as they are stated: a row needs a name and a title, and no more.
/// Where a row names a branch, review hangs on it what it knows of that branch: its pull request, and its stack.
/// A pull request that no row names a branch of makes no row of a group.
/// The inbox is worked out from what review holds, so the same input twice leaves it as it is.
///
/// A change is known while a row of the inbox names its branch: a row that a source states, or a row of a stack.
/// A client looks at one by following it, and review says what [became](ChangeUpdate) of each followed change,
/// and tells each forge which of its pull requests someone looks at.
///
/// It reads no clock, sets no timer and asks nobody: the edge hands it what happened at `now`,
/// and carries out what [`handle`](Self::handle) returns.
#[derive(Debug, Clone)]
pub struct Review {
    config: ReviewConfig,
    /// What each source of rows last stated. A source is one of review's when it has a key here.
    stated: BTreeMap<SourceId, StatedRows>,
    /// What each forge last said, by its host. A host has a forge when it has a key here.
    known: BTreeMap<ForgeHost, KnownPullRequests>,
    followers: u32,
    /// How many follow each change that anyone follows.
    change_followers: BTreeMap<ChangeId, u32>,
    /// The pull requests that the feed of each forge was last told someone looks at.
    looked_at: BTreeMap<ForgeHost, BTreeSet<PullRequestId>>,
    /// The changes that a stated row names, each with its pull request: what review's events are about.
    changes: BTreeMap<ChangeId, Option<PullRequestSummary>>,
    /// What each change is now that a row of the inbox names, the rows of a stack among them.
    contents: BTreeMap<ChangeId, ChangeContent>,
    inbox: Inbox,
}

impl Review {
    /// Review before anything happened: no source said anything, and nobody follows, so every feed rests.
    pub fn new(config: ReviewConfig) -> Self {
        let mut review = Self {
            stated: config
                .row_sources
                .keys()
                .map(|source| (source.clone(), StatedRows::default()))
                .collect(),
            known: config
                .forges
                .keys()
                .map(|host| (host.clone(), KnownPullRequests::waiting()))
                .collect(),
            config,
            followers: 0,
            change_followers: BTreeMap::new(),
            looked_at: BTreeMap::new(),
            changes: BTreeMap::new(),
            contents: BTreeMap::new(),
            inbox: Inbox::default(),
        };
        (review.inbox, review.changes) = review.build();
        review.contents = review.contents_of(&review.inbox);
        review
    }

    /// Takes one thing that happened at `now`, and returns what should happen, in order.
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Output> {
        let mut outputs = Vec::new();
        match input {
            Input::RowsStated { source, stated } => {
                if let Some(held) = self.stated.get_mut(&source) {
                    held.stated(stated);
                }
            }
            Input::Delivered(Delivery {
                host,
                pull_requests,
            }) => {
                if let Some(known) = self.known.get_mut(&host) {
                    known.delivered(&host, pull_requests, now);
                }
            }
            Input::FeedFailed { host, error } => {
                if let Some(known) = self.known.get_mut(&host) {
                    known.failed(error, now);
                }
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
                if followers > 0 {
                    self.change_followers.insert(change, followers);
                } else {
                    self.change_followers.remove(&change);
                }
            }
            Input::Requested { id, request } => {
                let answer = match request {
                    Request::Refresh { repository } => {
                        Answer::Refreshed(self.refresh(repository, &mut outputs))
                    }
                };
                outputs.push(Output::Answer { id, answer });
            }
        }
        self.follow_up(&mut outputs);
        outputs
    }

    /// The inbox as it is now.
    pub fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    /// What `change` is now, or `None` when review does not know it: no row of the inbox names its branch.
    pub fn content(&self, change: &ChangeId) -> Option<&ChangeContent> {
        self.contents.get(change)
    }

    /// The forge of the repository, or every forge, is asked now.
    /// A repository is known while a row names a branch of it, and one whose host has no forge asks nobody.
    fn refresh(
        &self,
        repository: Option<Repository>,
        outputs: &mut Vec<Output>,
    ) -> Result<(), RefreshError> {
        let hosts: Vec<ForgeHost> = match repository {
            Some(repository) => {
                let known = self
                    .changes
                    .keys()
                    .any(|change| change.repository == repository);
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

    fn follow_up(&mut self, outputs: &mut Vec<Output>) {
        let (inbox, changes) = self.build();
        let before = std::mem::replace(&mut self.changes, changes);
        if inbox != self.inbox {
            self.inbox = inbox;
            outputs.push(Output::Publish(self.inbox.clone()));
        }
        self.follow_up_changes(outputs);
        self.follow_up_looks(outputs);
        let events = events(&before, &self.changes);
        outputs.extend(events.into_iter().map(Output::Emit));
    }

    /// Says what became of each change that someone follows, and holds what every change is now.
    fn follow_up_changes(&mut self, outputs: &mut Vec<Output>) {
        let contents = self.contents_of(&self.inbox);
        let before = std::mem::replace(&mut self.contents, contents);
        for change in self.change_followers.keys() {
            let update = match (before.get(change), self.contents.get(change)) {
                (was, Some(now)) if was.map(|was| &was.summary) != Some(&now.summary) => {
                    ChangeUpdate::Summary(Box::new(now.summary.clone()))
                }
                (Some(_), None) => ChangeUpdate::Left,
                _ => continue,
            };
            outputs.push(Output::PublishChange {
                change: change.clone(),
                update,
            });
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

    /// What each change is now that a row of `inbox` names: what is attached to the first row that names it.
    fn contents_of(&self, inbox: &Inbox) -> BTreeMap<ChangeId, ChangeContent> {
        let mut contents = BTreeMap::new();
        for row in inbox.rows() {
            let Some((change, summary)) = self.summary_of(row) else {
                continue;
            };
            contents.entry(change).or_insert(ChangeContent { summary });
        }
        contents
    }

    /// The change that a row of the inbox names, with what the row says of it.
    fn summary_of(&self, row: &Row) -> Option<(ChangeId, ChangeSummary)> {
        let (change, base) = row
            .attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Branch { change, base } => Some((change, base)),
                _ => None,
            })?;
        let pull_request = row
            .attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::PullRequest(pull_request) => Some((**pull_request).clone()),
                _ => None,
            });
        let stack = row
            .attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Stack(place) => Some(place.clone()),
                _ => None,
            });
        let host = ForgeHost::of(&change.repository);
        let forge = self
            .known
            .get(&host)
            .map(|known| self.forge_source(&host, known));
        let summary = ChangeSummary {
            base: base.clone(),
            pull_request,
            stack,
            forge,
        };
        Some((change.clone(), summary))
    }

    /// The forge of `host` as a source of the inbox.
    fn forge_source(&self, host: &ForgeHost, known: &KnownPullRequests) -> Source {
        Source {
            id: SourceId::new(host.as_str()),
            title: self.config.forges.get(host).cloned().unwrap_or_default(),
            status: known.status().clone(),
        }
    }

    /// The inbox that what review holds makes, and the changes that its rows name.
    fn build(&self) -> (Inbox, BTreeMap<ChangeId, Option<PullRequestSummary>>) {
        let of_rows = self.stated.iter().map(|(id, stated)| Source {
            id: id.clone(),
            title: self.config.row_sources.get(id).cloned().unwrap_or_default(),
            status: match stated.as_of() {
                Some(at) => SourceStatus::Current { at },
                None => SourceStatus::Waiting,
            },
        });
        let forges = self
            .known
            .iter()
            .map(|(host, known)| self.forge_source(host, known));
        let sources = of_rows.chain(forges).collect();

        let stated = || self.stated.values().flat_map(StatedRows::iter);
        let branches = Branches::new(
            self.known
                .values()
                .flat_map(KnownPullRequests::pull_requests),
            stated().filter_map(|row| row.branch()),
        );
        let changes = stated()
            .filter_map(|row| row.branch())
            .map(|(change, _)| (change.clone(), branches.pull_request(change).cloned()))
            .collect();
        (Inbox::build(sources, stated(), &branches), changes)
    }
}

/// What changed between the changes that rows named before and the ones they name now.
fn events(
    before: &BTreeMap<ChangeId, Option<PullRequestSummary>>,
    after: &BTreeMap<ChangeId, Option<PullRequestSummary>>,
) -> Vec<ReviewEvent> {
    let mut events = Vec::new();
    for (id, now) in after {
        let Some(was) = before.get(id) else {
            events.push(ReviewEvent::ChangeAppeared { change: id.clone() });
            continue;
        };
        if let (Some(was), Some(now)) = (was, now)
            && was.head_commit != now.head_commit
        {
            events.push(ReviewEvent::ChangeMoved {
                change: id.clone(),
                head_commit: now.head_commit.clone(),
            });
        }
        if was != now {
            events.push(ReviewEvent::PullRequestChanged {
                change: id.clone(),
                pull_request: now.as_ref().map(|pr| pr.number),
            });
        }
    }
    for id in before.keys().filter(|id| !after.contains_key(*id)) {
        events.push(ReviewEvent::ChangeLeft { change: id.clone() });
    }
    events
}
