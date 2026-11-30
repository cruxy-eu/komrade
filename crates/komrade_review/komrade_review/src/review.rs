//! Review as one state machine: everything that happens goes in through [`Review::handle`], and what follows comes out.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::Repository;

use crate::change::{Change, ChangeId};
use crate::checkout::{Checkout, CheckoutId, CheckoutState, LocalChange, WatchedCheckout};
use crate::contracts::{FeedError, LocalChangesError};
use crate::event::ReviewEvent;
use crate::inbox::Inbox;
use crate::pull_request::Delivery;
use crate::request::{Answer, RefreshError, Request, RequestId};
use crate::vocabulary::Timestamp;
use crate::watching::{ForgeStatus, KnownPullRequests};

/// What review is set up with.
#[derive(Debug, Clone, Default)]
pub struct ReviewConfig {
    forges: BTreeSet<String>,
}

impl ReviewConfig {
    /// Review with a forge for each of these hosts, as `github.com`.
    pub fn new(forge_hosts: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        Self {
            forges: forge_hosts
                .into_iter()
                .map(|host| host.as_ref().to_lowercase())
                .collect(),
        }
    }

    /// Whether a forge is set up for the host of a repository.
    pub fn has_forge(&self, repository: &Repository) -> bool {
        self.forges.contains(repository.host())
    }
}

/// Something that happened, which review takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// The fleet's checkouts, the whole set, as the composition root routes them.
    CheckoutsChanged(Vec<Checkout>),
    /// Git's side read a checkout.
    LocalChangesChanged(LocalChange),
    /// Git's side could not read a checkout.
    LocalChangesFailed(LocalChangesError),
    /// A feed brought every open pull request of one repository.
    Delivered(Delivery),
    /// A feed could not ask for one repository.
    FeedFailed(FeedError),
    /// How many follow the live stream of review now.
    FollowersChanged { followers: u32 },
    /// A client asks something, under a number that its answer names.
    Requested { id: RequestId, request: Request },
}

/// What the edge does, in order, after an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Hand git's side the checkouts to look at, each with its base.
    WatchCheckouts(Vec<WatchedCheckout>),
    /// Hand each forge the watched repositories whose host it serves: the edge splits the set by host.
    Watch(BTreeSet<Repository>),
    /// Ask the forge of this watched repository for it at once.
    AskNow(Repository),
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

/// Review: the changes of my checkouts with what git and the forges know of each, and the inbox they make.
///
/// It reads no clock, sets no timer and asks nobody: the edge hands it what happened at `now`,
/// and carries out what [`handle`](Self::handle) returns.
/// It works when no forge is set up, and when none answers.
#[derive(Debug, Clone)]
pub struct Review {
    config: ReviewConfig,
    checkouts: BTreeMap<CheckoutId, (Checkout, Option<CheckoutState>)>,
    /// What the forge of each watched repository last said. A repository is watched when it has a key here.
    known: BTreeMap<Repository, KnownPullRequests>,
    followers: u32,
    watched_checkouts: Vec<WatchedCheckout>,
    inbox: Inbox,
}

impl Review {
    /// Review before anything happened: no checkouts, no forge asked, nobody following, so every feed rests.
    pub fn new(config: ReviewConfig) -> Self {
        Self {
            config,
            checkouts: BTreeMap::new(),
            known: BTreeMap::new(),
            followers: 0,
            watched_checkouts: Vec::new(),
            inbox: Inbox::default(),
        }
    }

    /// Takes one thing that happened at `now`, and returns what should happen, in order.
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Output> {
        let mut outputs = Vec::new();
        match input {
            Input::CheckoutsChanged(checkouts) => self.checkouts_changed(checkouts),
            Input::LocalChangesChanged(LocalChange { checkout, state }) => {
                if let Some((_, known)) = self.checkouts.get_mut(&checkout) {
                    *known = Some(state);
                }
            }
            Input::LocalChangesFailed(LocalChangesError::WorktreeGone { checkout }) => {
                if let Some((_, known)) = self.checkouts.get_mut(&checkout) {
                    *known = None;
                }
            }
            Input::LocalChangesFailed(LocalChangesError::Unreadable { .. }) => {}
            Input::Delivered(delivery) => {
                if let Some(known) = self.known.get_mut(&delivery.repository) {
                    known.delivered(delivery, now);
                }
            }
            Input::FeedFailed(error) => {
                if let Some(known) = self.known.get_mut(error.repository()) {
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

    /// The repositories review watches: the ones of my checkouts whose host has a forge.
    pub fn watched(&self) -> impl Iterator<Item = &Repository> {
        self.known.keys()
    }

    /// Git's side reads every checkout again, which it does for a set it is handed,
    /// and the forge of the repository, or of every watched one, is asked now.
    fn refresh(
        &self,
        repository: Option<Repository>,
        outputs: &mut Vec<Output>,
    ) -> Result<(), RefreshError> {
        if let Some(repository) = &repository
            && !self
                .checkouts
                .values()
                .any(|(checkout, _)| checkout.repository == *repository)
        {
            return Err(RefreshError::UnknownRepository {
                repository: repository.clone(),
            });
        }
        outputs.push(Output::WatchCheckouts(self.watched_checkouts.clone()));
        let asked: Vec<Repository> = match repository {
            Some(repository) => self
                .known
                .contains_key(&repository)
                .then_some(repository)
                .into_iter()
                .collect(),
            None => self.known.keys().cloned().collect(),
        };
        outputs.extend(asked.into_iter().map(Output::AskNow));
        Ok(())
    }

    /// A checkout keeps what git said of it while it names the same change.
    fn checkouts_changed(&mut self, checkouts: Vec<Checkout>) {
        let mut previous = std::mem::take(&mut self.checkouts);
        for checkout in checkouts {
            let id = checkout.id();
            let state = previous
                .remove(&id)
                .filter(|(before, _)| before.change() == checkout.change())
                .and_then(|(_, state)| state);
            self.checkouts.insert(id, (checkout, state));
        }
    }

    fn follow_up(&mut self, outputs: &mut Vec<Output>) {
        let watched: BTreeSet<Repository> = self
            .checkouts
            .values()
            .map(|(checkout, _)| &checkout.repository)
            .filter(|repository| self.config.has_forge(repository))
            .cloned()
            .collect();
        if !watched.iter().eq(self.known.keys()) {
            self.known
                .retain(|repository, _| watched.contains(repository));
            for repository in &watched {
                self.known
                    .entry(repository.clone())
                    .or_insert_with(KnownPullRequests::asking);
            }
            outputs.push(Output::Watch(watched));
        }

        let watched_checkouts = self.watched_checkouts();
        if watched_checkouts != self.watched_checkouts {
            self.watched_checkouts = watched_checkouts.clone();
            outputs.push(Output::WatchCheckouts(watched_checkouts));
        }

        let inbox = Inbox::build(self.changes(), |repository| {
            self.known
                .get(repository)
                .map_or(ForgeStatus::NoForge, |known| known.status().clone())
        });
        if inbox != self.inbox {
            let before = std::mem::replace(&mut self.inbox, inbox);
            outputs.push(Output::Publish(self.inbox.clone()));
            outputs.extend(events(&before, &self.inbox).into_iter().map(Output::Emit));
        }
    }

    /// Each checkout with its base: its pull request's when a forge knows one, and the branch its session started from otherwise.
    fn watched_checkouts(&self) -> Vec<WatchedCheckout> {
        self.checkouts
            .iter()
            .map(|(id, (checkout, _))| WatchedCheckout {
                checkout: id.clone(),
                base: self
                    .known
                    .get(&checkout.repository)
                    .and_then(|known| known.of_branch(&checkout.branch))
                    .map(|pr| pr.base.clone())
                    .or_else(|| checkout.started_from.clone()),
            })
            .collect()
    }

    /// Every change that git or a forge knows.
    fn changes(&self) -> Vec<Change> {
        let from_checkouts = self
            .checkouts
            .values()
            .map(|(checkout, _)| checkout.change());
        let from_forges = self.known.iter().flat_map(|(repository, known)| {
            known.of_own_branches().map(|pr| ChangeId {
                repository: repository.clone(),
                branch: pr.head.clone(),
            })
        });
        let ids: BTreeSet<ChangeId> = from_checkouts.chain(from_forges).collect();
        ids.into_iter()
            .filter_map(|id| {
                let checkouts = self
                    .checkouts
                    .values()
                    .filter(|(checkout, _)| checkout.change() == id)
                    .cloned()
                    .collect();
                let pull_request = self
                    .known
                    .get(&id.repository)
                    .and_then(|known| known.of_branch(&id.branch))
                    .cloned();
                Change::join(id, checkouts, pull_request)
            })
            .collect()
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
        if let Some(head_commit) = now.head_commit()
            && was.head_commit() != Some(head_commit)
        {
            events.push(ReviewEvent::ChangeMoved {
                change: id.clone(),
                head_commit: head_commit.clone(),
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
