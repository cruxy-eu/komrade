//! GitHub's feed as review follows it: the task that asks GitHub what the feed says to ask.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use chrono::TimeDelta;
use exn::Exn;
use futures::StreamExt;
use futures::stream::FuturesUnordered;
use komrade_github::{
    Answer, AskError, BRANCHES_PER_QUESTION, GitHubApi, HeadBranch, NumberIn, TitlesPage,
    WholePullRequest,
};
use komrade_kernel::{ItemNumber, Repository};
use komrade_review::{
    AskedBecause, ChangeId, ContentError, FeedError, FeedNews, ForgeAsked, ForgeContent, ForgeHost,
    ForgeItem, ForgeQuestion, FoundTitles, ItemText, MergedBranch, PullRequestContent,
    PullRequestFeed, PullRequestId, TitleWords,
};
use tokio::sync::{Mutex, mpsc, oneshot};

use crate::feed::{Effect, Event, Feed, GitHubFeedConfig, Question, asked, content, items, merges};

/// GitHub's feed: the open pull requests that I opened and the ones that ask for my review, as GitHub has them.
///
/// Next to them, it brings what was merged from the branches that review looks for merges of, and each question that it
/// asked, with what that cost.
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
        let asker = Asker {
            github,
            host: config.host.clone(),
            deliver,
        };
        tokio::spawn(run(Arc::new(asker), Feed::new(config), told));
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

    async fn merged_from(
        &self,
        branches: Vec<ChangeId>,
    ) -> exn::Result<Vec<MergedBranch>, FeedError> {
        let (answer, answered) = oneshot::channel();
        // The task runs while the feed lives, so it answers.
        let _ = self.told.send(Told::MergedFrom(branches, answer));
        answered_by_the_task(answered).await
    }

    async fn items(
        &self,
        number: ItemNumber,
        repositories: Vec<Repository>,
    ) -> exn::Result<BTreeMap<Repository, Option<ForgeItem>>, FeedError> {
        let (answer, answered) = oneshot::channel();
        // The task runs while the feed lives, so it answers.
        let _ = self.told.send(Told::Items(number, repositories, answer));
        answered_by_the_task(answered).await
    }

    async fn titles(
        &self,
        words: TitleWords,
        repositories: Vec<Repository>,
    ) -> exn::Result<FoundTitles, FeedError> {
        let (answer, answered) = oneshot::channel();
        // The task runs while the feed lives, so it answers.
        let _ = self.told.send(Told::Titles(words, repositories, answer));
        answered_by_the_task(answered).await
    }

    async fn item_text(
        &self,
        number: ItemNumber,
        repository: Repository,
    ) -> exn::Result<Option<ItemText>, FeedError> {
        let (answer, answered) = oneshot::channel();
        // The task runs while the feed lives, so it answers.
        let _ = self.told.send(Told::ItemText(number, repository, answer));
        answered_by_the_task(answered).await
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

impl PullRequestContent for GitHubFeed {
    async fn content(
        &self,
        pull_request: PullRequestId,
    ) -> exn::Result<ForgeContent, ContentError> {
        let (answer, answered) = oneshot::channel();
        // The task runs while the feed lives, so it answers.
        let _ = self.told.send(Told::Content(pull_request, answer));
        match answered_by_the_task(answered).await {
            Ok(content) => content.map_err(Exn::new),
            Err(error) => {
                let on_top = ContentError::NotAnswered {
                    error: (*error).clone(),
                };
                Err(error.raise(on_top))
            }
        }
    }
}

/// What the task answers someone who waits, or that it is gone.
async fn answered_by_the_task<T: Send + Sync>(
    answered: oneshot::Receiver<Result<T, FeedError>>,
) -> exn::Result<T, FeedError> {
    match answered.await {
        Ok(answer) => answer.map_err(Exn::new),
        Err(_) => Err(Exn::new(FeedError::Unreachable {
            reason: "the feed of GitHub stopped".into(),
        })),
    }
}

/// What the task of the feed is told.
enum Told {
    Event(Event),
    /// Someone waits for what was merged from these branches.
    MergedFrom(Vec<ChangeId>, MergedReply),
    /// Someone waits to hear what has this number in these repositories.
    Items(ItemNumber, Vec<Repository>, ItemsReply),
    /// Someone waits to hear which titles in these repositories have these words.
    Titles(TitleWords, Vec<Repository>, TitlesReply),
    /// Someone waits for the text of what has this number in this repository.
    ItemText(ItemNumber, Repository, TextReply),
    /// Someone looks at this pull request.
    Content(PullRequestId, ContentReply),
}

/// Where the one who asked what was merged from some branches waits.
type MergedReply = oneshot::Sender<Result<Vec<MergedBranch>, FeedError>>;

/// Where the one who asked what has a number waits.
type ItemsReply = oneshot::Sender<Result<BTreeMap<Repository, Option<ForgeItem>>, FeedError>>;

/// Where the one who asked for titles waits.
type TitlesReply = oneshot::Sender<Result<FoundTitles, FeedError>>;

/// Where the one who asked for a text waits.
type TextReply = oneshot::Sender<Result<Option<ItemText>, FeedError>>;

/// Where the one who asked what a pull request says in full waits.
type ContentReply = oneshot::Sender<Result<Result<ForgeContent, ContentError>, FeedError>>;

/// What GitHub answered.
enum Answered {
    /// The answer to a question of the feed.
    ToTheFeed(Event),
    /// The answer to someone who asked after some branches.
    MergedFrom {
        answer: Result<Vec<komrade_github::MergedBranch>, AskError>,
        reply: MergedReply,
    },
    /// The answer to someone who asked what has a number.
    Items {
        number: ItemNumber,
        answer: Result<Vec<NumberIn>, AskError>,
        reply: ItemsReply,
    },
    /// The answer to someone who asked for titles.
    Titles {
        answer: Result<TitlesPage, AskError>,
        reply: TitlesReply,
    },
    /// The answer to someone who asked for a text.
    ItemText {
        answer: Result<Option<komrade_github::ItemText>, AskError>,
        reply: TextReply,
    },
    /// The answer to someone who looks at a pull request.
    Content {
        answer: Result<Option<WholePullRequest>, AskError>,
        reply: ContentReply,
    },
}

/// A question that is with GitHub.
type Asked = Pin<Box<dyn Future<Output = Answered> + Send>>;

/// Asks GitHub, and says each question to review.
struct Asker<G> {
    github: G,
    host: ForgeHost,
    deliver: mpsc::UnboundedSender<Result<FeedNews, FeedError>>,
}

impl<G> Asker<G> {
    /// Hands review `news`. Nobody takes it once the feed is dropped.
    fn say(&self, news: Result<FeedNews, FeedError>) {
        let _ = self.deliver.send(news);
    }

    /// What `answer` brings, once GitHub gave it. Review is told of the question before anybody has the answer, also
    /// when the feed has no use for it any more: it cost the same.
    async fn answer_to<T>(
        &self,
        question: ForgeQuestion,
        because: AskedBecause,
        answer: impl Future<Output = Answer<T>>,
    ) -> exn::Result<T, AskError> {
        let asked_at = Instant::now();
        let answer = answer.await;
        let took = TimeDelta::from_std(asked_at.elapsed()).unwrap_or(TimeDelta::MAX);
        if let Some(outcome) = asked::outcome(&answer) {
            self.say(Ok(FeedNews::Asked(ForgeAsked {
                host: self.host.clone(),
                question,
                because,
                took,
                outcome,
            })));
        }
        answer.found
    }
}

/// Hands the feed what it is told and what GitHub answers, and carries out what the feed returns, until the feed
/// is dropped.
async fn run<G: GitHubApi + 'static>(
    asker: Arc<Asker<G>>,
    mut feed: Feed,
    mut told: mpsc::UnboundedReceiver<Told>,
) {
    let mut asked: FuturesUnordered<Asked> = FuturesUnordered::new();
    loop {
        let event = tokio::select! {
            told = told.recv() => match told {
                Some(Told::Event(event)) => event,
                Some(Told::MergedFrom(branches, answer)) => {
                    match feed.asked_to_wait(chrono::Utc::now()) {
                        Some(error) => {
                            let _ = answer.send(Err(error));
                        }
                        None => asked.push(Box::pin(ask_merged_from(
                            Arc::clone(&asker),
                            branches,
                            answer,
                        ))),
                    }
                    continue;
                }
                Some(Told::Items(number, repositories, answer)) => {
                    match feed.asked_to_wait(chrono::Utc::now()) {
                        Some(error) => {
                            let _ = answer.send(Err(error));
                        }
                        None => asked.push(Box::pin(ask_items(
                            Arc::clone(&asker),
                            number,
                            repositories,
                            answer,
                        ))),
                    }
                    continue;
                }
                Some(Told::Titles(words, repositories, answer)) => {
                    match feed.asked_to_wait(chrono::Utc::now()) {
                        Some(error) => {
                            let _ = answer.send(Err(error));
                        }
                        None => asked.push(Box::pin(ask_titles(
                            Arc::clone(&asker),
                            words,
                            repositories,
                            answer,
                        ))),
                    }
                    continue;
                }
                Some(Told::ItemText(number, repository, answer)) => {
                    match feed.asked_to_wait(chrono::Utc::now()) {
                        Some(error) => {
                            let _ = answer.send(Err(error));
                        }
                        None => asked.push(Box::pin(ask_item_text(
                            Arc::clone(&asker),
                            number,
                            repository,
                            answer,
                        ))),
                    }
                    continue;
                }
                Some(Told::Content(pull_request, answer)) => {
                    match feed.asked_to_wait(chrono::Utc::now()) {
                        Some(error) => {
                            let _ = answer.send(Err(error));
                        }
                        None => asked.push(Box::pin(ask_content(
                            Arc::clone(&asker),
                            pull_request,
                            answer,
                        ))),
                    }
                    continue;
                }
                None => return,
            },
            Some(answered) = asked.next() => match answered {
                Answered::ToTheFeed(event) => event,
                Answered::MergedFrom { answer, reply } => {
                    // The feed hears of a limit before whoever asked does, so nobody asks on.
                    let merged = match answer {
                        Ok(found) => Ok(found
                            .iter()
                            .filter_map(|found| merges::merged_branch(feed.host(), found))
                            .collect()),
                        Err(error) => Err(feed.failed(error)),
                    };
                    let _ = reply.send(merged);
                    continue;
                }
                Answered::Items { number, answer, reply } => {
                    let items = match answer {
                        Ok(found) => Ok(found
                            .into_iter()
                            .filter_map(|found| items::item_in(feed.host(), number, found))
                            .collect()),
                        Err(error) => Err(feed.failed(error)),
                    };
                    let _ = reply.send(items);
                    continue;
                }
                Answered::Titles { answer, reply } => {
                    let titles = match answer {
                        Ok(page) => Ok(items::titles_in(feed.host(), page)),
                        Err(error) => Err(feed.failed(error)),
                    };
                    let _ = reply.send(titles);
                    continue;
                }
                Answered::ItemText { answer, reply } => {
                    let text = match answer {
                        Ok(found) => Ok(found.map(|text| ItemText::new(text.0))),
                        Err(error) => Err(feed.failed(error)),
                    };
                    let _ = reply.send(text);
                    continue;
                }
                Answered::Content { answer, reply } => {
                    let content = match answer {
                        Ok(whole) => Ok(content::content(whole)),
                        Err(error) => Err(feed.failed(error)),
                    };
                    let _ = reply.send(content);
                    continue;
                }
            },
        };
        for effect in feed.handle(event, chrono::Utc::now()) {
            match effect {
                Effect::Ask(question) => asked.push(Box::pin(ask(Arc::clone(&asker), question))),
                Effect::AskForMerges {
                    question,
                    branches,
                    because,
                } => {
                    asked.push(Box::pin(ask_for_merges(
                        Arc::clone(&asker),
                        question,
                        branches,
                        because,
                    )));
                }
                Effect::Deliver(delivery) => asker.say(Ok(FeedNews::PullRequests(delivery))),
                Effect::DeliverMerges(found) => asker.say(Ok(FeedNews::Merges(found))),
                Effect::Fail(error) => asker.say(Err(error)),
            }
        }
    }
}

/// Asks GitHub one question, and returns its answer as the event that the feed takes.
///
/// The feed decides on the error on top. What caused it is logged here, where it stops.
async fn ask<G: GitHubApi>(asker: Arc<Asker<G>>, question: Question) -> Answered {
    let answer = asker.github.pull_requests(&question.pages);
    let answer = asker
        .answer_to(ForgeQuestion::PullRequests, question.because, answer)
        .await;
    Answered::ToTheFeed(Event::Answered {
        question: question.number,
        answer: answer.map_err(|error| {
            tracing::warn!(error = ?error, "GitHub gave no answer");
            (*error).clone()
        }),
    })
}

/// Asks GitHub what was merged from `branches`, and returns its answer as the event that the feed takes.
async fn ask_for_merges<G: GitHubApi>(
    asker: Arc<Asker<G>>,
    question: u64,
    branches: Vec<HeadBranch>,
    because: AskedBecause,
) -> Answered {
    let answer = merged_from(&asker, &branches, because).await;
    Answered::ToTheFeed(Event::MergesAnswered {
        question,
        answer: answer.map_err(|error| {
            tracing::warn!(error = ?error, "GitHub did not say what was merged");
            (*error).clone()
        }),
    })
}

/// What was merged from `branches`, as many as one question takes.
async fn merged_from<G: GitHubApi>(
    asker: &Asker<G>,
    branches: &[HeadBranch],
    because: AskedBecause,
) -> exn::Result<Vec<komrade_github::MergedBranch>, AskError> {
    let question = ForgeQuestion::Merges {
        branches: branches.len(),
    };
    let answer = asker.github.merged_from(branches);
    asker.answer_to(question, because, answer).await
}

/// Asks GitHub what was merged from `branches`, for the one who waits for `reply`: as many questions as they take, one
/// after the other, and none after one that fails.
async fn ask_merged_from<G: GitHubApi>(
    asker: Arc<Asker<G>>,
    branches: Vec<ChangeId>,
    reply: MergedReply,
) -> Answered {
    let branches: Vec<HeadBranch> = branches.iter().map(merges::head_branch).collect();
    let mut found = Vec::new();
    for asked in branches.chunks(BRANCHES_PER_QUESTION) {
        match merged_from(&asker, asked, AskedBecause::SomebodyWaits).await {
            Ok(answer) => found.extend(answer),
            Err(error) => {
                tracing::warn!(error = ?error, "GitHub did not say what was merged");
                let answer = Err((*error).clone());
                return Answered::MergedFrom { answer, reply };
            }
        }
    }
    Answered::MergedFrom {
        answer: Ok(found),
        reply,
    }
}

/// Asks GitHub what has `number` in `repositories`, for the one who waits for `reply`.
async fn ask_items<G: GitHubApi>(
    asker: Arc<Asker<G>>,
    number: ItemNumber,
    repositories: Vec<Repository>,
    reply: ItemsReply,
) -> Answered {
    let repositories: Vec<_> = repositories.iter().map(items::name_of).collect();
    let question = ForgeQuestion::Number {
        number,
        repositories: repositories.len(),
    };
    let answer = asker.github.items(number.get(), &repositories);
    let answer = asker
        .answer_to(question, AskedBecause::SomebodyWaits, answer)
        .await;
    let answer = answer.map_err(|error| {
        tracing::warn!(error = ?error, "GitHub did not say what has a number");
        (*error).clone()
    });
    Answered::Items {
        number,
        answer,
        reply,
    }
}

/// Asks GitHub which titles in `repositories` have `words`, for the one who waits for `reply`.
async fn ask_titles<G: GitHubApi>(
    asker: Arc<Asker<G>>,
    words: TitleWords,
    repositories: Vec<Repository>,
    reply: TitlesReply,
) -> Answered {
    let repositories: Vec<_> = repositories.iter().map(items::name_of).collect();
    let question = ForgeQuestion::Titles {
        repositories: repositories.len(),
    };
    let answer = asker.github.titles(words.as_slice(), &repositories);
    let answer = asker
        .answer_to(question, AskedBecause::SomebodyWaits, answer)
        .await;
    let answer = answer.map_err(|error| {
        tracing::warn!(error = ?error, "GitHub did not say which titles have some words");
        (*error).clone()
    });
    Answered::Titles { answer, reply }
}

/// Asks GitHub for the text of what has `number` in `repository`, for the one who waits for `reply`.
async fn ask_item_text<G: GitHubApi>(
    asker: Arc<Asker<G>>,
    number: ItemNumber,
    repository: Repository,
    reply: TextReply,
) -> Answered {
    let name = items::name_of(&repository);
    let question = ForgeQuestion::Text { number, repository };
    let answer = asker.github.item_text(number.get(), &name);
    let answer = asker
        .answer_to(question, AskedBecause::SomebodyWaits, answer)
        .await;
    let answer = answer.map_err(|error| {
        tracing::warn!(error = ?error, "GitHub did not say the text of a number");
        (*error).clone()
    });
    Answered::ItemText { answer, reply }
}

/// Asks GitHub what `pull_request` says in full, for the one who waits for `reply`.
async fn ask_content<G: GitHubApi>(
    asker: Arc<Asker<G>>,
    pull_request: PullRequestId,
    reply: ContentReply,
) -> Answered {
    let PullRequestId { repository, number } = pull_request;
    let name = items::name_of(&repository);
    let answer = asker.github.whole_pull_request(number.get(), &name);
    let answer = match ItemNumber::new(number.get()) {
        Ok(number) => {
            let question = ForgeQuestion::Content { number, repository };
            let because = AskedBecause::PullRequestLookedAt;
            asker.answer_to(question, because, answer).await
        }
        // Both numbers start at 1.
        Err(_) => Ok(None),
    };
    let answer = answer.map_err(|error| {
        tracing::warn!(error = ?error, "GitHub did not say what a pull request says in full");
        (*error).clone()
    });
    Answered::Content { answer, reply }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use chrono::TimeZone;
    use komrade_github::{
        Budget, CommitChecks, FoundPullRequests, ListPage, OpenPullRequest, Pages, RepositoryName,
        Spent,
    };
    use komrade_review::{
        AskOutcome, BranchName, CheckCounts, Checks, CommitId, Concern, Points, Timestamp,
    };
    use tokio::sync::Notify;

    use super::*;

    const NUMBER: u64 = 4;

    fn config() -> GitHubFeedConfig {
        GitHubFeedConfig::new(ForgeHost::new("github.com").unwrap())
    }

    fn at_ten() -> Timestamp {
        chrono::Utc
            .with_ymd_and_hms(2026, 11, 30, 10, 0, 0)
            .unwrap()
    }

    /// An answer that does not say what it cost.
    fn of_unknown_cost<T>(found: Result<T, AskError>) -> Answer<T> {
        Answer {
            found: found.map_err(Exn::new),
            spent: Spent::NotSaid,
        }
    }

    /// No answer, because `gh` hands out no token.
    fn signed_out<T>() -> Answer<T> {
        Answer {
            found: Err(Exn::new(AskError::NotSignedIn)),
            spent: Spent::Nothing,
        }
    }

    /// The question that the feed says next, with why and how it ended.
    async fn asked_next(feed: &GitHubFeed) -> (ForgeQuestion, AskedBecause, AskOutcome) {
        let news = feed.next().await;
        let Ok(FeedNews::Asked(asked)) = news else {
            panic!("a question comes next: {news:?}");
        };
        assert_eq!(asked.host, config().host);
        assert!(asked.took >= TimeDelta::zero(), "{asked:?}");
        (asked.question, asked.because, asked.outcome)
    }

    const ANSWERED: AskOutcome = AskOutcome::Answered { points: None };

    /// GitHub with one open pull request, [`NUMBER`] of `acme/widgets`, which its login opened,
    /// and one check that passed on its head.
    struct OnePullRequest;

    impl GitHubApi for OnePullRequest {
        async fn pull_requests(&self, _pages: &Pages) -> Answer<FoundPullRequests> {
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
                checks: Some(CommitChecks {
                    passed: 1,
                    failed: 0,
                    running: 0,
                }),
                stack: None,
            };
            let found = FoundPullRequests {
                opened: Some(ListPage {
                    pull_requests: vec![opened],
                    next: None,
                }),
                asking_review: Some(ListPage {
                    pull_requests: Vec::new(),
                    next: None,
                }),
            };
            let left = Budget {
                limit: 5000,
                remaining: 4943,
                resets_at: at_ten(),
            };
            Answer {
                found: Ok(found),
                spent: Spent::Points { cost: 1, left },
            }
        }

        async fn merged_from(
            &self,
            _branches: &[HeadBranch],
        ) -> Answer<Vec<komrade_github::MergedBranch>> {
            of_unknown_cost(Ok(Vec::new()))
        }

        async fn items(
            &self,
            _number: u64,
            _repositories: &[RepositoryName],
        ) -> Answer<Vec<NumberIn>> {
            of_unknown_cost(Ok(Vec::new()))
        }

        async fn titles(
            &self,
            _words: &[String],
            _repositories: &[RepositoryName],
        ) -> Answer<TitlesPage> {
            of_unknown_cost(Ok(TitlesPage::default()))
        }

        async fn item_text(
            &self,
            _number: u64,
            _repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::ItemText>> {
            of_unknown_cost(Ok(None))
        }

        async fn whole_pull_request(
            &self,
            _number: u64,
            _repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::WholePullRequest>> {
            panic!("no content is asked for");
        }
    }

    /// GitHub for a login that `gh` hands out no token for.
    struct SignedOut;

    impl GitHubApi for SignedOut {
        async fn pull_requests(&self, _pages: &Pages) -> Answer<FoundPullRequests> {
            signed_out()
        }

        async fn merged_from(
            &self,
            _branches: &[HeadBranch],
        ) -> Answer<Vec<komrade_github::MergedBranch>> {
            signed_out()
        }

        async fn items(
            &self,
            _number: u64,
            _repositories: &[RepositoryName],
        ) -> Answer<Vec<NumberIn>> {
            signed_out()
        }

        async fn titles(
            &self,
            _words: &[String],
            _repositories: &[RepositoryName],
        ) -> Answer<TitlesPage> {
            signed_out()
        }

        async fn item_text(
            &self,
            _number: u64,
            _repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::ItemText>> {
            signed_out()
        }

        async fn whole_pull_request(
            &self,
            _number: u64,
            _repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::WholePullRequest>> {
            signed_out()
        }
    }

    #[tokio::test]
    async fn a_feed_that_is_told_to_work_asks_github_and_hands_review_the_whole_set() {
        let feed = GitHubFeed::start(OnePullRequest, config());

        feed.work().await;
        let points = Points {
            cost: 1,
            remaining: 4943,
            limit: 5000,
            resets_at: at_ten(),
        };
        assert_eq!(
            asked_next(&feed).await,
            (
                ForgeQuestion::PullRequests,
                AskedBecause::BeganToWork,
                AskOutcome::Answered {
                    points: Some(points)
                }
            ),
            "the question comes before what it brought"
        );
        let FeedNews::PullRequests(delivery) = feed.next().await.unwrap() else {
            panic!("the open pull requests come next");
        };

        assert_eq!(delivery.host, config().host);
        let passed = CheckCounts {
            passed: 1,
            ..CheckCounts::default()
        };
        let delivered: Vec<_> = delivery
            .pull_requests
            .iter()
            .map(|pr| {
                (
                    pr.repository.to_string(),
                    pr.number.get(),
                    pr.concern,
                    pr.checks,
                )
            })
            .collect();
        assert_eq!(
            delivered,
            [(
                "github.com/acme/widgets".to_owned(),
                NUMBER,
                Some(Concern::OpenedByMe),
                Checks::Counted(passed)
            )]
        );
    }

    #[tokio::test]
    async fn a_feed_that_is_asked_now_delivers_again_and_one_that_is_not_signed_in_says_so() {
        let feed = GitHubFeed::start(OnePullRequest, config());
        feed.work().await;
        asked_next(&feed).await;
        let first = feed.next().await.unwrap();

        feed.ask_now().await;
        let (_, because, _) = asked_next(&feed).await;
        assert_eq!(because, AskedBecause::ToldToAsk);
        assert_eq!(feed.next().await.unwrap(), first);

        let signed_out = GitHubFeed::start(SignedOut, config());
        signed_out.ask_now().await;
        assert_eq!(
            *signed_out.next().await.unwrap_err(),
            FeedError::NotSignedIn,
            "nothing was sent, so no question is said"
        );
    }

    #[tokio::test]
    async fn a_resting_feed_is_asked_after_a_branch_and_does_not_name_one_that_github_says_nothing_of()
     {
        let change = ChangeId {
            repository: "github.com/acme/widgets".parse().unwrap(),
            branch: BranchName::new("feature/login").unwrap(),
        };
        let says_nothing = GitHubFeed::start(OnePullRequest, config());
        let signed_out = GitHubFeed::start(SignedOut, config());

        let nothing = says_nothing.merged_from(vec![change.clone()]).await;
        let not_signed_in = signed_out.merged_from(vec![change]).await.unwrap_err();

        assert_eq!(nothing.unwrap(), []);
        assert_eq!(*not_signed_in, FeedError::NotSignedIn);
    }

    /// GitHub of which every question about merges has this answer, and which counts them.
    struct Merges {
        answer: Result<Vec<komrade_github::MergedBranch>, AskError>,
        asked: Arc<AtomicUsize>,
    }

    impl Merges {
        /// The feed over it, which rests, and how often it was asked.
        fn feed(
            answer: Result<Vec<komrade_github::MergedBranch>, AskError>,
        ) -> (GitHubFeed, Arc<AtomicUsize>) {
            let asked = Arc::new(AtomicUsize::new(0));
            let github = Self {
                answer,
                asked: Arc::clone(&asked),
            };
            (GitHubFeed::start(github, config()), asked)
        }
    }

    impl GitHubApi for Merges {
        async fn pull_requests(&self, _pages: &Pages) -> Answer<FoundPullRequests> {
            panic!("no list is asked for");
        }

        async fn merged_from(
            &self,
            _branches: &[HeadBranch],
        ) -> Answer<Vec<komrade_github::MergedBranch>> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            of_unknown_cost(self.answer.clone())
        }

        async fn items(
            &self,
            _number: u64,
            _repositories: &[RepositoryName],
        ) -> Answer<Vec<NumberIn>> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            of_unknown_cost(self.answer.clone().map(|_| Vec::new()))
        }

        async fn titles(
            &self,
            _words: &[String],
            _repositories: &[RepositoryName],
        ) -> Answer<TitlesPage> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            of_unknown_cost(self.answer.clone().map(|_| TitlesPage::default()))
        }

        async fn item_text(
            &self,
            _number: u64,
            _repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::ItemText>> {
            panic!("no text is asked for");
        }

        async fn whole_pull_request(
            &self,
            _number: u64,
            _repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::WholePullRequest>> {
            panic!("no content is asked for");
        }
    }

    /// GitHub that has issue [`NUMBER`] in `acme/widgets`, and lets its login read no other repository.
    struct OneIssue;

    impl GitHubApi for OneIssue {
        async fn pull_requests(&self, _pages: &Pages) -> Answer<FoundPullRequests> {
            panic!("no list is asked for");
        }

        async fn merged_from(
            &self,
            _branches: &[HeadBranch],
        ) -> Answer<Vec<komrade_github::MergedBranch>> {
            panic!("no merge is asked for");
        }

        async fn items(
            &self,
            number: u64,
            repositories: &[RepositoryName],
        ) -> Answer<Vec<NumberIn>> {
            assert_eq!(number, NUMBER);
            let of = |repository: &RepositoryName| match repository.name.as_str() {
                "widgets" => NumberIn::Item {
                    repository: repository.clone(),
                    item: komrade_github::Item {
                        title: "the tail stops".into(),
                        author: "ada".into(),
                        state: komrade_github::ItemState::Closed,
                        kind: komrade_github::ItemKind::Issue,
                    },
                },
                _ => NumberIn::NotReadable {
                    repository: repository.clone(),
                },
            };
            of_unknown_cost(Ok(repositories.iter().map(of).collect()))
        }

        async fn titles(
            &self,
            words: &[String],
            repositories: &[RepositoryName],
        ) -> Answer<TitlesPage> {
            assert_eq!(words, ["tail"]);
            let of = |repository: &RepositoryName| komrade_github::Titled {
                repository: repository.clone(),
                number: NUMBER,
                item: komrade_github::Item {
                    title: "the tail stops".into(),
                    author: "ada".into(),
                    state: komrade_github::ItemState::Open,
                    kind: komrade_github::ItemKind::Issue,
                },
            };
            of_unknown_cost(Ok(TitlesPage {
                titled: repositories.iter().map(of).collect(),
                has_more: true,
            }))
        }

        async fn item_text(
            &self,
            _number: u64,
            _repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::ItemText>> {
            let text = komrade_github::ItemText("It stops.".into());
            of_unknown_cost(Ok(Some(text)))
        }

        async fn whole_pull_request(
            &self,
            number: u64,
            repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::WholePullRequest>> {
            assert_eq!(repository.to_string(), "acme/widgets");
            Answer {
                found: Ok(
                    (number == NUMBER).then(|| komrade_github::WholePullRequest {
                        head_commit: "1".repeat(40),
                        opened_by: None,
                        opened_at: chrono::DateTime::UNIX_EPOCH,
                        description: komrade_github::ItemText("It stops.".into()),
                        checks: komrade_github::HeadChecks::NotSaid,
                        timeline: komrade_github::Timeline {
                            entries: Vec::new(),
                            left_out: 0,
                        },
                    }),
                ),
                spent: Spent::NotSaid,
            }
        }
    }

    #[tokio::test]
    async fn a_resting_feed_says_which_titles_have_some_words_and_that_there_are_more() {
        let feed = GitHubFeed::start(OneIssue, config());
        let widgets: Repository = "github.com/acme/widgets".parse().unwrap();
        let words = TitleWords::of("Tail").unwrap();

        let found = feed.titles(words, vec![widgets.clone()]).await.unwrap();

        assert_eq!(found.extent, komrade_review::Extent::Newest);
        let [item] = found.items.as_slice() else {
            panic!("one issue: {found:?}");
        };
        assert_eq!((&item.repository, item.number.get()), (&widgets, NUMBER));
    }

    #[tokio::test]
    async fn a_resting_feed_says_what_has_a_number_and_nothing_of_a_repository_it_cannot_read() {
        let feed = GitHubFeed::start(OneIssue, config());
        let widgets: Repository = "github.com/acme/widgets".parse().unwrap();
        let gears: Repository = "github.com/acme/gears".parse().unwrap();
        let number = ItemNumber::new(NUMBER).unwrap();

        let asked = vec![widgets.clone(), gears.clone()];
        let answer = feed.items(number, asked).await.unwrap();

        let item = ForgeItem {
            repository: widgets.clone(),
            number,
            title: "the tail stops".into(),
            author: "ada".into(),
            kind: komrade_review::ItemKind::Issue {
                state: komrade_review::IssueState::Closed,
            },
        };
        assert_eq!(answer.get(&widgets), Some(&Some(item)));
        assert_eq!(answer.get(&gears), None);
    }

    #[tokio::test]
    async fn a_resting_feed_says_the_text_of_a_number_or_why_it_cannot() {
        let widgets: Repository = "github.com/acme/widgets".parse().unwrap();
        let number = ItemNumber::new(NUMBER).unwrap();

        let feed = GitHubFeed::start(OneIssue, config());
        let text = feed.item_text(number, widgets.clone()).await.unwrap();
        assert_eq!(text, Some(ItemText::new("It stops.")));

        let feed = GitHubFeed::start(SignedOut, config());
        let refused = feed.item_text(number, widgets).await.unwrap_err();
        assert_eq!(*refused, FeedError::NotSignedIn);
    }

    fn pull_request(number: u64) -> PullRequestId {
        PullRequestId {
            repository: "github.com/acme/widgets".parse().unwrap(),
            number: komrade_review::PullRequestNumber::new(number).unwrap(),
        }
    }

    #[tokio::test]
    async fn a_resting_feed_says_what_a_pull_request_says_in_full_and_why_it_does_not() {
        let feed = GitHubFeed::start(OneIssue, config());
        let content = feed.content(pull_request(NUMBER)).await.unwrap();
        assert_eq!(
            content.description,
            komrade_review::LongText::whole("It stops.")
        );
        let (question, because, _) = asked_next(&feed).await;
        assert_eq!(because, AskedBecause::PullRequestLookedAt);
        assert!(
            matches!(question, ForgeQuestion::Content { number, .. } if number.get() == NUMBER)
        );

        let none = feed.content(pull_request(NUMBER + 1)).await.unwrap_err();
        assert_eq!(*none, ContentError::NoPullRequest);

        let feed = GitHubFeed::start(SignedOut, config());
        let refused = feed.content(pull_request(NUMBER)).await.unwrap_err();
        let error = FeedError::NotSignedIn;
        assert_eq!(*refused, ContentError::NotAnswered { error });
    }

    fn login_form() -> ChangeId {
        ChangeId {
            repository: "github.com/acme/widgets".parse().unwrap(),
            branch: BranchName::new("feature/login").unwrap(),
        }
    }

    #[tokio::test]
    async fn a_resting_feed_answers_what_was_merged_from_one_branch() {
        let merged_at = chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap();
        let (feed, _) = Merges::feed(Ok(vec![komrade_github::MergedBranch {
            branch: merges::head_branch(&login_form()),
            pull_requests: vec![komrade_github::MergedPullRequest {
                number: NUMBER,
                head_commit: "1".repeat(40),
                merged_at,
                title: "add login".into(),
                base: "main".into(),
                url: "https://github.com/acme/widgets/pull/5".into(),
            }],
            open: Vec::new(),
            closed: Vec::new(),
        }]));

        let answer = feed.merged_from(vec![login_form()]).await.unwrap();

        let [merged] = &answer[..] else {
            panic!("one branch was asked after: {answer:?}");
        };
        assert_eq!(merged.change, login_form());
        let head = CommitId::new(&"1".repeat(40)).unwrap();
        assert_eq!(merged.at(&head).map(|it| it.number.get()), Some(NUMBER));
    }

    #[tokio::test]
    async fn many_branches_are_asked_after_in_as_few_questions_as_they_take() {
        let (feed, asked) = Merges::feed(Ok(Vec::new()));
        let branches = (0..=BRANCHES_PER_QUESTION).map(|number| ChangeId {
            branch: BranchName::new(&format!("feature/{number}")).unwrap(),
            ..login_form()
        });

        feed.merged_from(branches.collect()).await.unwrap();

        assert_eq!(asked.load(Ordering::SeqCst), 2);
        for branches in [BRANCHES_PER_QUESTION, 1] {
            assert_eq!(
                asked_next(&feed).await,
                (
                    ForgeQuestion::Merges { branches },
                    AskedBecause::SomebodyWaits,
                    ANSWERED
                )
            );
        }
    }

    #[tokio::test]
    async fn after_github_asked_to_wait_neither_another_branch_nor_a_round_asks_it() {
        let until = chrono::Utc::now() + chrono::TimeDelta::hours(1);
        let (feed, asked) = Merges::feed(Err(AskError::AskedToWait { until }));
        let wait = FeedError::AskedToWait { until };

        assert_eq!(
            *feed.merged_from(vec![login_form()]).await.unwrap_err(),
            wait
        );
        assert_eq!(
            *feed.merged_from(vec![login_form()]).await.unwrap_err(),
            wait
        );
        let number = ItemNumber::new(NUMBER).unwrap();
        let looked_up = feed.items(number, vec![login_form().repository]).await;
        assert_eq!(*looked_up.unwrap_err(), wait);
        let words = TitleWords::of("tail").unwrap();
        let titles = feed.titles(words, vec![login_form().repository]).await;
        assert_eq!(*titles.unwrap_err(), wait);
        feed.work().await;

        let (_, _, outcome) = asked_next(&feed).await;
        assert_eq!(outcome, AskOutcome::MustWait { until });
        assert_eq!(
            *feed.next().await.unwrap_err(),
            wait,
            "what was not asked is no question"
        );
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_question_of_someone_who_waits_is_said_and_no_word_that_they_search_with() {
        let feed = GitHubFeed::start(OneIssue, config());
        let widgets = login_form().repository;
        let number = ItemNumber::new(NUMBER).unwrap();
        let words = TitleWords::of("tail").unwrap();

        feed.items(number, vec![widgets.clone()]).await.unwrap();
        feed.titles(words, vec![widgets.clone()]).await.unwrap();
        feed.item_text(number, widgets.clone()).await.unwrap();

        let questions = [
            ForgeQuestion::Number {
                number,
                repositories: 1,
            },
            ForgeQuestion::Titles { repositories: 1 },
            ForgeQuestion::Text {
                number,
                repository: widgets,
            },
        ];
        for question in questions {
            let said = asked_next(&feed).await;
            assert!(!format!("{said:?}").contains("tail"), "{said:?}");
            assert_eq!(said, (question, AskedBecause::SomebodyWaits, ANSWERED));
        }
    }

    /// GitHub that answers the question for the lists once it is told to, and knows at once that nothing has a number.
    struct Slow(Arc<Notify>);

    impl GitHubApi for Slow {
        async fn pull_requests(&self, pages: &Pages) -> Answer<FoundPullRequests> {
            self.0.notified().await;
            OnePullRequest.pull_requests(pages).await
        }

        async fn merged_from(
            &self,
            _branches: &[HeadBranch],
        ) -> Answer<Vec<komrade_github::MergedBranch>> {
            panic!("no merge is asked for");
        }

        async fn items(
            &self,
            _number: u64,
            _repositories: &[RepositoryName],
        ) -> Answer<Vec<NumberIn>> {
            Answer {
                found: Ok(Vec::new()),
                spent: Spent::Nothing,
            }
        }

        async fn titles(
            &self,
            _words: &[String],
            _repositories: &[RepositoryName],
        ) -> Answer<TitlesPage> {
            panic!("no title is asked for");
        }

        async fn item_text(
            &self,
            _number: u64,
            _repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::ItemText>> {
            panic!("no text is asked for");
        }

        async fn whole_pull_request(
            &self,
            _number: u64,
            _repository: &RepositoryName,
        ) -> Answer<Option<komrade_github::WholePullRequest>> {
            panic!("no content is asked for");
        }
    }

    #[tokio::test]
    async fn a_question_whose_answer_comes_when_the_feed_rests_again_is_said_all_the_same() {
        let answers = Arc::new(Notify::new());
        let feed = GitHubFeed::start(Slow(Arc::clone(&answers)), config());

        feed.work().await;
        feed.rest().await;
        // The feed takes what it is told in order, so it rests once this is answered.
        let number = ItemNumber::new(NUMBER).unwrap();
        feed.items(number, Vec::new()).await.unwrap();
        answers.notify_one();

        let (question, because, _) = asked_next(&feed).await;
        assert_eq!(
            (question, because),
            (ForgeQuestion::PullRequests, AskedBecause::BeganToWork)
        );

        feed.ask_now().await;
        answers.notify_one();
        let (_, because, _) = asked_next(&feed).await;
        assert_eq!(
            because,
            AskedBecause::ToldToAsk,
            "what the first one brought was of no use any more"
        );
    }
}
