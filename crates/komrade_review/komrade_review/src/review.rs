//! Review as one state machine: everything that happens goes in through [`Review::handle`], and what follows comes out.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::Repository;

use crate::change::{Change, ChangeId};
use crate::checkout::{Checkout, StatedCheckouts};
use crate::contracts::FeedError;
use crate::event::ReviewEvent;
use crate::forge::KnownPullRequests;
use crate::inbox::Inbox;
use crate::pull_request::{Delivery, PullRequestSummary};
use crate::request::{Answer, RefreshError, Request, RequestId};
use crate::source::{Source, SourceKind, SourceStatus};
use crate::vocabulary::{ForgeHost, Timestamp};

/// What review is set up with.
#[derive(Debug, Clone, Default)]
pub struct ReviewConfig {
    forges: BTreeSet<ForgeHost>,
}

impl ReviewConfig {
    /// Review with a forge for each of these hosts.
    pub fn new(forge_hosts: impl IntoIterator<Item = ForgeHost>) -> Self {
        Self {
            forges: forge_hosts.into_iter().collect(),
        }
    }

    /// The hosts that have a forge.
    pub fn forges(&self) -> impl Iterator<Item = &ForgeHost> {
        self.forges.iter()
    }
}

/// Something that happened, which review takes.
///
/// Each input that brings state brings the whole of what its source knows, so taking one twice changes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// The sessions stated my checkouts: every worktree of mine with a branch, as they were at `as_of`.
    /// A set that is older than the one review holds is left out.
    CheckoutsChanged {
        as_of: Timestamp,
        checkouts: Vec<Checkout>,
    },
    /// A feed brought every open pull request that concerns me on its forge.
    Delivered(Delivery),
    /// The feed of the forge of `host` could not ask it.
    FeedFailed { host: ForgeHost, error: FeedError },
    /// How many follow the live stream of review now.
    FollowersChanged { followers: u32 },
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
    /// Send the inbox, as it is now, to the followers.
    Publish(Inbox),
    /// Hand on an event.
    Emit(ReviewEvent),
    /// Answer the request of that number.
    Answer { id: RequestId, answer: Answer },
}

/// Review: my checkouts as changes, each with the pull request its forge last delivered for it,
/// and the inbox they make.
///
/// A checkout makes a row, and a pull request is attached to the row of its repository and its head branch:
/// a pull request without a checkout of mine makes none.
/// The inbox is worked out from what review holds, so the same input twice leaves it as it is.
///
/// It reads no clock, sets no timer and asks nobody: the edge hands it what happened at `now`,
/// and carries out what [`handle`](Self::handle) returns.
#[derive(Debug, Clone)]
pub struct Review {
    checkouts: StatedCheckouts,
    /// What each forge last said, by its host. A host has a forge when it has a key here.
    known: BTreeMap<ForgeHost, KnownPullRequests>,
    followers: u32,
    inbox: Inbox,
}

impl Review {
    /// Review before anything happened: no source said anything, and nobody follows, so every feed rests.
    pub fn new(config: ReviewConfig) -> Self {
        let mut review = Self {
            checkouts: StatedCheckouts::default(),
            known: config
                .forges()
                .map(|host| (host.clone(), KnownPullRequests::waiting()))
                .collect(),
            followers: 0,
            inbox: Inbox::default(),
        };
        review.inbox = review.build();
        review
    }

    /// Takes one thing that happened at `now`, and returns what should happen, in order.
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Output> {
        let mut outputs = Vec::new();
        match input {
            Input::CheckoutsChanged { as_of, checkouts } => {
                self.checkouts.stated(as_of, checkouts);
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

    /// The forge of the repository, or every forge, is asked now.
    /// A repository is known while it has a change in the inbox, and one whose host has no forge asks nobody.
    fn refresh(
        &self,
        repository: Option<Repository>,
        outputs: &mut Vec<Output>,
    ) -> Result<(), RefreshError> {
        let hosts: Vec<ForgeHost> = match repository {
            Some(repository) => {
                let known = self
                    .inbox
                    .groups
                    .iter()
                    .any(|group| group.repository == repository);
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
        let inbox = self.build();
        if inbox != self.inbox {
            let before = std::mem::replace(&mut self.inbox, inbox);
            outputs.push(Output::Publish(self.inbox.clone()));
            outputs.extend(events(&before, &self.inbox).into_iter().map(Output::Emit));
        }
    }

    /// The inbox that what review holds makes.
    fn build(&self) -> Inbox {
        let sessions = Source {
            kind: SourceKind::Sessions,
            status: match self.checkouts.as_of() {
                Some(at) => SourceStatus::Current { at },
                None => SourceStatus::Waiting,
            },
        };
        let forges = self.known.iter().map(|(host, known)| Source {
            kind: SourceKind::Forge(host.clone()),
            status: known.status().clone(),
        });
        let sources = std::iter::once(sessions).chain(forges).collect();

        let mut checkouts: BTreeMap<ChangeId, Vec<Checkout>> = BTreeMap::new();
        for checkout in self.checkouts.iter() {
            checkouts
                .entry(checkout.change())
                .or_default()
                .push(checkout.clone());
        }
        let changes = checkouts.into_iter().filter_map(|(id, checkouts)| {
            let pull_request = self.pull_request_of(&id).cloned();
            Change::join(id, checkouts, pull_request)
        });
        Inbox::build(sources, changes)
    }

    /// The pull request of a change, as the forge of its repository last delivered it.
    ///
    /// Two open pull requests can come from one branch, into two bases: the one with the lowest number is the change's.
    fn pull_request_of(&self, id: &ChangeId) -> Option<&PullRequestSummary> {
        self.known
            .get(&ForgeHost::of(&id.repository))?
            .pull_requests()
            .find(|pull_request| Change::is_of(id, pull_request))
    }
}

/// What changed between two inboxes, change by change.
fn events(before: &Inbox, after: &Inbox) -> Vec<ReviewEvent> {
    let changes = |inbox| -> BTreeMap<ChangeId, Change> {
        Inbox::entries(inbox)
            .map(|entry| (entry.change.id().clone(), entry.change.clone()))
            .collect()
    };
    let before = changes(before);
    let after = changes(after);
    let mut events = Vec::new();
    for (id, now) in &after {
        let Some(was) = before.get(id) else {
            events.push(ReviewEvent::ChangeAppeared { change: id.clone() });
            continue;
        };
        if let (Some(was_at), Some(now_at)) = (was.head_commit(), now.head_commit())
            && was_at != now_at
        {
            events.push(ReviewEvent::ChangeMoved {
                change: id.clone(),
                head_commit: now_at.clone(),
            });
        }
        if was.pull_request() != now.pull_request() {
            events.push(ReviewEvent::PullRequestChanged {
                change: id.clone(),
                pull_request: now.pull_request().map(|pr| pr.number),
            });
        }
    }
    for id in before.keys().filter(|id| !after.contains_key(*id)) {
        events.push(ReviewEvent::ChangeLeft { change: id.clone() });
    }
    events
}
