//! GitHub's feed as a state machine: which questions an event leads to, and what an answer changes in the set it holds.
//!
//! It asks in rounds. A round starts when the feed is told to work or to ask now, and when someone starts to look
//! at a pull request, and at no other moment.
//! It asks GitHub for the two lists of pull requests that concern me, page after page up to its limit,
//! and ends with one delivery of the whole set. After that it asks what was merged from the branches that review looks
//! for merges of and that have no open pull request, many in one question.
//! Nothing here waits or reads a clock: the adapter hands in what happened and when, and asks what it is told to.

pub(crate) mod asked;
pub(crate) mod content;
pub(crate) mod items;
pub(crate) mod merges;
mod summary;

use std::collections::{BTreeSet, VecDeque};

use komrade_github::{
    AskError, BRANCHES_PER_QUESTION, Cursor, FoundPullRequests, HeadBranch, MergedBranch,
    OpenPullRequest, PAGE_SIZE, Page, Pages,
};
use komrade_review::{
    AskedBecause, ChangeId, Concern, Delivery, FeedError, ForgeHost, MergesFound, PullRequestId,
    Timestamp,
};

/// How GitHub's feed is set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubFeedConfig {
    /// The host review knows GitHub by.
    pub host: ForgeHost,
    /// The most open pull requests read: `review.pull_request_limit`.
    pub pull_request_limit: u32,
}

impl GitHubFeedConfig {
    /// The most open pull requests read, until someone sets it.
    pub const PULL_REQUEST_LIMIT: u32 = 200;

    /// The feed of the forge that review knows as `host`, with the default limit.
    pub fn new(host: ForgeHost) -> Self {
        Self {
            host,
            pull_request_limit: Self::PULL_REQUEST_LIMIT,
        }
    }
}

/// A question to GitHub, under the number that its answer names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Question {
    pub(crate) number: u64,
    pub(crate) pages: Pages,
    pub(crate) because: AskedBecause,
}

/// Something that happened, which the feed takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Event {
    /// Someone follows the inbox.
    Work,
    /// Nobody follows the inbox.
    Rest,
    /// These pull requests are open on a review screen, and no other.
    LookAt(BTreeSet<PullRequestId>),
    /// Checkouts have these branches, and what was merged from them is not known.
    LookForMerges(BTreeSet<ChangeId>),
    /// Review asks to be brought up to date at once.
    AskNow,
    /// GitHub answered the question of that number, or gave no answer.
    Answered {
        question: u64,
        answer: Result<FoundPullRequests, AskError>,
    },
    /// GitHub said what was merged from the branches of the question of that number, or gave no answer.
    MergesAnswered {
        question: u64,
        answer: Result<Vec<MergedBranch>, AskError>,
    },
}

/// What the adapter does, in order, after an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Ask GitHub, and hand the answer back as an event.
    Ask(Question),
    /// Ask GitHub what was merged from these branches, and hand the answer back as an event.
    AskForMerges {
        question: u64,
        branches: Vec<HeadBranch>,
        because: AskedBecause,
    },
    /// Hand review the whole set.
    Deliver(Delivery),
    /// Hand review what was merged from some branches.
    DeliverMerges(MergesFound),
    /// Tell review why GitHub could not be asked.
    Fail(FeedError),
}

/// GitHub's feed: whether it works, which pull requests someone looks at, until when GitHub asked to wait,
/// and the round that is asking, if any.
///
/// It holds no pull request between two rounds: each round reads the whole set again.
#[derive(Debug)]
pub(crate) struct Feed {
    config: GitHubFeedConfig,
    working: bool,
    /// The pull requests that are open on a review screen.
    looked_at: BTreeSet<PullRequestId>,
    /// GitHub asked to wait until this moment.
    wait_until: Option<Timestamp>,
    /// How many questions were asked, which numbers the next one.
    questions: u64,
    round: Option<Round>,
    /// The branches that review looks for merges of.
    looked_for: BTreeSet<ChangeId>,
    look: Option<Look>,
}

/// The question about merges that is with GitHub, and the branches that are still to be asked after.
#[derive(Debug)]
struct Look {
    asked: u64,
    rest: VecDeque<ChangeId>,
    because: AskedBecause,
}

/// What a round asks once it delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AfterDelivery {
    /// What was merged from the branches that review looks for merges of.
    WhatWasMerged,
    /// Nothing: someone only looks at a pull request.
    Nothing,
}

/// One bringing up to date: the question that is with GitHub, and what the pages before it brought.
#[derive(Debug)]
struct Round {
    asked: u64,
    after: AfterDelivery,
    /// What began it. What would have begun another one meanwhile changes nothing of that.
    because: AskedBecause,
    opened: Vec<OpenPullRequest>,
    asking_review: Vec<OpenPullRequest>,
}

impl Feed {
    /// A feed that rests.
    pub(crate) fn new(config: GitHubFeedConfig) -> Self {
        Self {
            config,
            working: false,
            looked_at: BTreeSet::new(),
            wait_until: None,
            questions: 0,
            round: None,
            looked_for: BTreeSet::new(),
            look: None,
        }
    }

    /// Takes one thing that happened at `now`, and returns what should happen, in order.
    pub(crate) fn handle(&mut self, event: Event, now: Timestamp) -> Vec<Effect> {
        match event {
            Event::Work => {
                if std::mem::replace(&mut self.working, true) {
                    return Vec::new();
                }
                self.begin(AfterDelivery::WhatWasMerged, AskedBecause::BeganToWork, now)
            }
            Event::Rest => {
                self.working = false;
                self.round = None;
                self.look = None;
                Vec::new()
            }
            Event::LookAt(pull_requests) => {
                // A round brings every pull request, so one round is enough for all that joined, and a round that
                // is asking brings them too.
                let joined = !pull_requests.is_subset(&self.looked_at);
                self.looked_at = pull_requests;
                if joined {
                    self.begin(
                        AfterDelivery::Nothing,
                        AskedBecause::PullRequestLookedAt,
                        now,
                    )
                } else {
                    Vec::new()
                }
            }
            Event::LookForMerges(branches) => {
                let joined = branches.difference(&self.looked_for).cloned().collect();
                self.looked_for = branches;
                self.joined(joined, now)
            }
            Event::AskNow => self.begin(AfterDelivery::WhatWasMerged, AskedBecause::ToldToAsk, now),
            Event::Answered { question, answer } => self.answered(question, answer, now),
            Event::MergesAnswered { question, answer } => {
                self.merges_answered(question, answer, now)
            }
        }
    }

    /// The most pull requests read, as a count.
    fn limit(&self) -> usize {
        usize::try_from(self.config.pull_request_limit).unwrap_or(usize::MAX)
    }

    /// Starts a round, unless one is asking already or GitHub asked to wait.
    /// A round that is asking takes over what the new one would have asked after its delivery.
    fn begin(
        &mut self,
        after: AfterDelivery,
        because: AskedBecause,
        now: Timestamp,
    ) -> Vec<Effect> {
        if let Some(round) = &mut self.round {
            if after == AfterDelivery::WhatWasMerged {
                round.after = after;
            }
            return Vec::new();
        }
        let round = Round {
            asked: 0,
            after,
            because,
            opened: Vec::new(),
            asking_review: Vec::new(),
        };
        let first_page = page(self.limit(), None);
        self.go_on(round, first_page.clone(), first_page, now)
    }

    /// Takes the answer to the question of the round that is asking, and goes on with the round.
    /// An answer to any other question changes nothing: its round was given up.
    fn answered(
        &mut self,
        question: u64,
        answer: Result<FoundPullRequests, AskError>,
        now: Timestamp,
    ) -> Vec<Effect> {
        let Some(mut round) = self.round.take_if(|round| round.asked == question) else {
            return Vec::new();
        };
        let found = match answer {
            Ok(found) => found,
            Err(error) => return vec![Effect::Fail(self.failed(error))],
        };
        let limit = self.limit();
        let next_of_opened = found.opened.and_then(|list| {
            round.opened.extend(list.pull_requests);
            list.next
        });
        let next_of_asking_review = found.asking_review.and_then(|list| {
            round.asking_review.extend(list.pull_requests);
            list.next
        });
        let opened = next_of_opened
            .and_then(|next| page(limit.saturating_sub(round.opened.len()), Some(next)));
        let room_for_asking_review =
            limit.saturating_sub(round.opened.len() + round.asking_review.len());
        let asking_review =
            next_of_asking_review.and_then(|next| page(room_for_asking_review, Some(next)));
        self.go_on(round, opened, asking_review, now)
    }

    /// Asks for the pages that are still to read, or delivers when there is none.
    ///
    /// A round that has pages to read when GitHub asked to wait is given up, as one that GitHub did not answer:
    /// what it read is not the whole set. Another question than its own can be what GitHub asked to wait after.
    fn go_on(
        &mut self,
        mut round: Round,
        opened: Option<Page>,
        asking_review: Option<Page>,
        now: Timestamp,
    ) -> Vec<Effect> {
        if opened.is_none() && asking_review.is_none() {
            let (after, because) = (round.after, round.because);
            let delivery = self.delivery(round);
            if after == AfterDelivery::Nothing {
                return vec![Effect::Deliver(delivery)];
            }
            let open: BTreeSet<ChangeId> = delivery
                .pull_requests
                .iter()
                .filter(|pull_request| !pull_request.from_fork)
                .map(|pull_request| ChangeId {
                    repository: pull_request.repository.clone(),
                    branch: pull_request.head.clone(),
                })
                .collect();
            let mut effects = vec![Effect::Deliver(delivery)];
            // A look that is asking is given up for this one, which asks after its branches too.
            self.look = None;
            let branches = self.looked_for.difference(&open).cloned().collect();
            effects.extend(self.look_for(branches, because, now));
            return effects;
        }
        if let Some(error) = self.asked_to_wait(now) {
            return vec![Effect::Fail(error)];
        }
        self.questions += 1;
        round.asked = self.questions;
        let because = round.because;
        self.round = Some(round);
        vec![Effect::Ask(Question {
            number: self.questions,
            pages: Pages {
                opened,
                asking_review,
            },
            because,
        })]
    }

    /// Review looks for merges of `branches` too now. A feed that rests waits for its next round, and so does one
    /// whose round asks after every branch when it ends.
    fn joined(&mut self, branches: VecDeque<ChangeId>, now: Timestamp) -> Vec<Effect> {
        let round_asks = self
            .round
            .as_ref()
            .is_some_and(|round| round.after == AfterDelivery::WhatWasMerged);
        if !self.working || round_asks {
            return Vec::new();
        }
        if let Some(look) = &mut self.look {
            look.rest.extend(branches);
            return Vec::new();
        }
        self.look_for(branches, AskedBecause::BranchesJoined, now)
            .into_iter()
            .collect()
    }

    /// Asks after the first of `branches`, as many as one question takes. `None` when there is none, and
    /// while GitHub asked to wait: the next round asks after them.
    fn look_for(
        &mut self,
        mut branches: VecDeque<ChangeId>,
        because: AskedBecause,
        now: Timestamp,
    ) -> Option<Effect> {
        if self.asked_to_wait(now).is_some() {
            return None;
        }
        let asked: Vec<HeadBranch> = branches
            .drain(..branches.len().min(BRANCHES_PER_QUESTION))
            .map(|change| merges::head_branch(&change))
            .collect();
        if asked.is_empty() {
            return None;
        }
        self.questions += 1;
        self.look = Some(Look {
            asked: self.questions,
            rest: branches,
            because,
        });
        Some(Effect::AskForMerges {
            question: self.questions,
            branches: asked,
            because,
        })
    }

    /// Takes the answer to the question about merges that is asking, and asks after the next branches.
    ///
    /// Without an answer the branches are asked after again in the next round. Review does not hear of it: the open
    /// pull requests it was handed are as current as before.
    fn merges_answered(
        &mut self,
        question: u64,
        answer: Result<Vec<MergedBranch>, AskError>,
        now: Timestamp,
    ) -> Vec<Effect> {
        let Some(look) = self.look.take_if(|look| look.asked == question) else {
            return Vec::new();
        };
        let found = match answer {
            Ok(found) => found,
            Err(error) => {
                self.failed(error);
                return Vec::new();
            }
        };
        let found = MergesFound {
            host: self.config.host.clone(),
            branches: found
                .iter()
                .filter_map(|branch| merges::merged_branch(&self.config.host, branch))
                .collect(),
        };
        let mut effects = vec![Effect::DeliverMerges(found)];
        effects.extend(self.look_for(look.rest, look.because, now));
        effects
    }

    /// The whole set: what I opened first, then what asks for my review, up to the limit.
    /// A pull request that is on both lists is mine.
    fn delivery(&self, round: Round) -> Delivery {
        let mine = round
            .opened
            .into_iter()
            .map(|pull_request| (pull_request, Concern::OpenedByMe));
        let asked = round
            .asking_review
            .into_iter()
            .map(|pull_request| (pull_request, Concern::AsksMyReview));
        let mut named = BTreeSet::new();
        let pull_requests = mine
            .chain(asked)
            .filter(|(pull_request, _)| {
                named.insert((pull_request.repository.clone(), pull_request.number))
            })
            .take(self.limit())
            .filter_map(|(pull_request, concern)| {
                summary::summary(&self.config.host, &pull_request, concern)
            })
            .collect();
        Delivery {
            host: self.config.host.clone(),
            pull_requests,
        }
    }

    /// GitHub gave no answer: why, in review's words. When it asked to wait, the feed waits.
    pub(crate) fn failed(&mut self, error: AskError) -> FeedError {
        match error {
            AskError::NotSignedIn => FeedError::NotSignedIn,
            AskError::AskedToWait { until } => {
                // Two questions can be with GitHub at once, and the longest wait it asked for counts.
                self.wait_until = self.wait_until.max(Some(until));
                FeedError::AskedToWait { until }
            }
            AskError::Unreachable { reason } => FeedError::Unreachable { reason },
        }
    }

    /// The forge this feed is of.
    pub(crate) fn host(&self) -> &ForgeHost {
        &self.config.host
    }

    /// Why GitHub is not to be asked at `now`, when it asked to wait.
    pub(crate) fn asked_to_wait(&self, now: Timestamp) -> Option<FeedError> {
        let until = self.wait_until.filter(|until| now < *until)?;
        Some(FeedError::AskedToWait { until })
    }
}

/// The page of a list that starts after `after`, when the limit leaves `room` for more of it.
fn page(room: usize, after: Option<Cursor>) -> Option<Page> {
    let first = u32::try_from(room).unwrap_or(u32::MAX).min(PAGE_SIZE);
    (first > 0).then_some(Page { first, after })
}

#[cfg(test)]
mod tests;
