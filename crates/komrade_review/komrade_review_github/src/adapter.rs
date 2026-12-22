//! GitHub's feed as review follows it: the task that asks GitHub what the feed says to ask.

use std::pin::Pin;
use std::sync::Arc;

use exn::Exn;
use futures::StreamExt;
use futures::stream::FuturesUnordered;
use komrade_github::{GitHubApi, HeadBranch};
use komrade_review::{
    ChangeId, FeedError, FeedNews, ForgeHost, MergedBranch, PullRequestFeed, PullRequestId,
};
use tokio::sync::{Mutex, mpsc, oneshot};

use crate::feed::{Effect, Event, Feed, GitHubFeedConfig, Question, feed_error, merges};

/// GitHub's feed: the open pull requests that I opened and the ones that ask for my review, as GitHub has them.
///
/// Next to them, it brings what was merged from the branches that review looks for merges of.
///
/// It asks GitHub when it is told to work after a rest, when someone starts to look at a pull request and when it
/// is asked to, and at no other moment: it has no timer. Each time, it hands review the whole set, or why GitHub could not be asked.
/// It rests until it is told to work.
pub struct GitHubFeed {
    told: mpsc::UnboundedSender<Told>,
    delivered: Mutex<mpsc::UnboundedReceiver<Result<FeedNews, FeedError>>>,
}

impl GitHubFeed {
    /// Starts the task of the feed over `github`, on the runtime that the caller runs on.
    /// It asks nothing until it is told to work.
    pub fn start<G: GitHubApi + 'static>(github: G, config: GitHubFeedConfig) -> Self {
        let (tell, told) = mpsc::unbounded_channel();
        let (deliver, delivered) = mpsc::unbounded_channel();
        tokio::spawn(run(Arc::new(github), Feed::new(config), told, deliver));
        Self {
            told: tell,
            delivered: Mutex::new(delivered),
        }
    }

    fn tell(&self, event: Event) {
        // The task runs while the feed lives, so the channel is open.
        let _ = self.told.send(Told::Event(event));
    }
}

impl PullRequestFeed for GitHubFeed {
    async fn work(&self) {
        self.tell(Event::Work);
    }

    async fn rest(&self) {
        self.tell(Event::Rest);
    }

    async fn look_at(&self, pull_requests: Vec<PullRequestId>) {
        self.tell(Event::LookAt(pull_requests.into_iter().collect()));
    }

    async fn ask_now(&self) {
        self.tell(Event::AskNow);
    }

    async fn look_for_merges(&self, branches: Vec<ChangeId>) {
        self.tell(Event::LookForMerges(branches.into_iter().collect()));
    }

    async fn merged_from(&self, change: ChangeId) -> exn::Result<MergedBranch, FeedError> {
        let (answer, answered) = oneshot::channel();
        // The task runs while the feed lives, so it answers.
        let _ = self.told.send(Told::MergedFrom(change, answer));
        match answered.await {
            Ok(answer) => answer.map_err(Exn::new),
            Err(_) => Err(Exn::new(FeedError::Unreachable {
                reason: "the feed of GitHub stopped".into(),
            })),
        }
    }

    async fn next(&self) -> exn::Result<FeedNews, FeedError> {
        let mut delivered = self.delivered.lock().await;
        match delivered.recv().await {
            Some(delivered) => delivered.map_err(Exn::new),
            // The task is gone, so nothing will ever be delivered.
            None => std::future::pending().await,
        }
    }
}

/// What the task of the feed is told.
enum Told {
    Event(Event),
    /// Someone waits for what was merged from the branch of this change.
    MergedFrom(ChangeId, oneshot::Sender<Result<MergedBranch, FeedError>>),
}

/// A question that is with GitHub, as the event its answer becomes.
type Asked = Pin<Box<dyn Future<Output = Event> + Send>>;

/// Hands the feed what it is told and what GitHub answers, and carries out what the feed returns, until the feed
/// is dropped.
async fn run<G: GitHubApi + 'static>(
    github: Arc<G>,
    mut feed: Feed,
    mut told: mpsc::UnboundedReceiver<Told>,
    deliver: mpsc::UnboundedSender<Result<FeedNews, FeedError>>,
) {
    let mut asked: FuturesUnordered<Asked> = FuturesUnordered::new();
    loop {
        let event = tokio::select! {
            told = told.recv() => match told {
                Some(Told::Event(event)) => event,
                Some(Told::MergedFrom(change, answer)) => {
                    match feed.asked_to_wait(chrono::Utc::now()) {
                        Some(error) => {
                            let _ = answer.send(Err(error));
                        }
                        None => {
                            tokio::spawn(answer_merged_from(
                                Arc::clone(&github),
                                feed.host().clone(),
                                change,
                                answer,
                            ));
                        }
                    }
                    continue;
                }
                None => return,
            },
            Some(answered) = asked.next() => answered,
        };
        for effect in feed.handle(event, chrono::Utc::now()) {
            match effect {
                Effect::Ask(question) => asked.push(Box::pin(ask(Arc::clone(&github), question))),
                Effect::AskForMerges { question, branches } => {
                    asked.push(Box::pin(ask_for_merges(
                        Arc::clone(&github),
                        question,
                        branches,
                    )));
                }
                Effect::Deliver(delivery) => {
                    let _ = deliver.send(Ok(FeedNews::PullRequests(delivery)));
                }
                Effect::DeliverMerges(found) => {
                    let _ = deliver.send(Ok(FeedNews::Merges(found)));
                }
                Effect::Fail(error) => {
                    let _ = deliver.send(Err(error));
                }
            }
        }
    }
}

/// Asks GitHub one question, and returns its answer as the event that the feed takes.
///
/// The feed decides on the error on top. What caused it is logged here, where it stops.
async fn ask<G: GitHubApi>(github: Arc<G>, question: Question) -> Event {
    let answer = github.pull_requests(&question.pages).await;
    Event::Answered {
        question: question.number,
        answer: answer.map_err(|error| {
            tracing::warn!(error = ?error, "GitHub gave no answer");
            (*error).clone()
        }),
    }
}

/// Asks GitHub what was merged from `branches`, and returns its answer as the event that the feed takes.
async fn ask_for_merges<G: GitHubApi>(
    github: Arc<G>,
    question: u64,
    branches: Vec<HeadBranch>,
) -> Event {
    let answer = github.merged_from(&branches).await;
    Event::MergesAnswered {
        question,
        answer: answer.map_err(|error| {
            tracing::warn!(error = ?error, "GitHub did not say what was merged");
            (*error).clone()
        }),
    }
}

/// Asks GitHub what was merged from the branch of `change`, and hands it to who waits for `answer`.
async fn answer_merged_from<G: GitHubApi>(
    github: Arc<G>,
    host: ForgeHost,
    change: ChangeId,
    answer: oneshot::Sender<Result<MergedBranch, FeedError>>,
) {
    let branch = merges::head_branch(&change);
    let merged = match github.merged_from(std::slice::from_ref(&branch)).await {
        Ok(found) => found
            .iter()
            .find_map(|found| merges::merged_branch(&host, found))
            .ok_or_else(|| FeedError::Unreachable {
                reason: format!("GitHub said nothing of {}", branch.repository),
            }),
        Err(error) => {
            tracing::warn!(error = ?error, "GitHub did not say what was merged");
            Err(feed_error(&error))
        }
    };
    let _ = answer.send(merged);
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use komrade_github::{
        AskError, CommitChecks, FoundPullRequests, ListPage, OpenPullRequest, Pages, RepositoryName,
    };
    use komrade_review::{BranchName, Concern};

    use super::*;

    const NUMBER: u64 = 4;

    fn config() -> GitHubFeedConfig {
        GitHubFeedConfig::new(ForgeHost::new("github.com").unwrap())
    }

    /// GitHub with one open pull request, [`NUMBER`] of `acme/widgets`, which its login opened,
    /// and one check that passed on its head.
    struct OnePullRequest;

    impl GitHubApi for OnePullRequest {
        async fn pull_requests(&self, _pages: &Pages) -> exn::Result<FoundPullRequests, AskError> {
            let opened = OpenPullRequest {
                repository: RepositoryName {
                    owner: "acme".into(),
                    name: "widgets".into(),
                },
                number: NUMBER,
                title: "add the login form".into(),
                author: "someone".into(),
                draft: false,
                head: "feature/login".into(),
                head_commit: "1".repeat(40),
                base: "main".into(),
                from_fork: false,
                updated_at: chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap(),
                url: format!("https://github.com/acme/widgets/pull/{NUMBER}"),
                clone_url: "https://github.com/acme/widgets.git".into(),
                checks: CommitChecks {
                    passed: 1,
                    failed: 0,
                    running: 0,
                },
                stack: None,
            };
            Ok(FoundPullRequests {
                opened: Some(ListPage {
                    pull_requests: vec![opened],
                    next: None,
                }),
                asking_review: Some(ListPage {
                    pull_requests: Vec::new(),
                    next: None,
                }),
            })
        }

        async fn merged_from(
            &self,
            _branches: &[HeadBranch],
        ) -> exn::Result<Vec<komrade_github::MergedBranch>, AskError> {
            Ok(Vec::new())
        }
    }

    /// GitHub for a login that `gh` hands out no token for.
    struct SignedOut;

    impl GitHubApi for SignedOut {
        async fn pull_requests(&self, _pages: &Pages) -> exn::Result<FoundPullRequests, AskError> {
            Err(Exn::new(AskError::NotSignedIn))
        }

        async fn merged_from(
            &self,
            _branches: &[HeadBranch],
        ) -> exn::Result<Vec<komrade_github::MergedBranch>, AskError> {
            Err(Exn::new(AskError::NotSignedIn))
        }
    }

    #[tokio::test]
    async fn a_feed_that_is_told_to_work_asks_github_and_hands_review_the_whole_set() {
        let feed = GitHubFeed::start(OnePullRequest, config());

        feed.work().await;
        let FeedNews::PullRequests(delivery) = feed.next().await.unwrap() else {
            panic!("the open pull requests come first");
        };

        assert_eq!(delivery.host, config().host);
        let delivered: Vec<_> = delivery
            .pull_requests
            .iter()
            .map(|pr| {
                (
                    pr.repository.to_string(),
                    pr.number.get(),
                    pr.concern,
                    pr.checks.passed,
                )
            })
            .collect();
        assert_eq!(
            delivered,
            [(
                "github.com/acme/widgets".to_owned(),
                NUMBER,
                Some(Concern::OpenedByMe),
                1
            )]
        );
    }

    #[tokio::test]
    async fn a_feed_that_is_asked_now_delivers_again_and_one_that_is_not_signed_in_says_so() {
        let feed = GitHubFeed::start(OnePullRequest, config());
        feed.work().await;
        let first = feed.next().await.unwrap();

        feed.ask_now().await;
        assert_eq!(feed.next().await.unwrap(), first);

        let signed_out = GitHubFeed::start(SignedOut, config());
        signed_out.ask_now().await;
        assert_eq!(
            *signed_out.next().await.unwrap_err(),
            FeedError::NotSignedIn
        );
    }

    #[tokio::test]
    async fn a_resting_feed_is_asked_for_one_branch_and_no_answer_for_it_is_a_failure() {
        let change = ChangeId {
            repository: "github.com/acme/widgets".parse().unwrap(),
            branch: BranchName::new("feature/login").unwrap(),
        };
        let says_nothing = GitHubFeed::start(OnePullRequest, config());
        let signed_out = GitHubFeed::start(SignedOut, config());

        let nothing = says_nothing.merged_from(change.clone()).await.unwrap_err();
        let not_signed_in = signed_out.merged_from(change).await.unwrap_err();

        assert!(matches!(&*nothing, FeedError::Unreachable { .. }));
        assert_eq!(*not_signed_in, FeedError::NotSignedIn);
    }
}
