//! The feed of a forge in memory.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::TimeDelta;
use exn::Exn;
use komrade_kernel::{ItemNumber, Repository};
use komrade_review::{
    AskOutcome, AskedBecause, ChangeId, ChecksAtMerge, CommitId, ContentError, Delivery, Extent,
    FeedError, FeedNews, ForgeAsked, ForgeContent, ForgeHost, ForgeItem, ForgeQuestion,
    FoundTitles, ItemText, MergeMethod, MergeStands, MergeWhat, Mergeable, MergeableError,
    MergedBranch, MergedDetails, MergedPullRequest, MergesFound, NotMerged, PullRequestContent,
    PullRequestFeed, PullRequestId, PullRequestMerge, PullRequestSummary, ReviewsAtMerge,
    TitleWords, Unmerged,
};

use tokio::sync::watch;

use crate::queue::Queue;

/// The feed of a forge from a list: the open pull requests that concern me there.
///
/// It delivers its whole list when it is told to work after a rest, when it is asked now,
/// when someone starts to look at one of its pull requests, as a forge that has to be asked,
/// and when the list changes while it works, as a forge that tells.
/// After each delivery it says what was [merged](Self::merge) from the branches that review looks for merges of.
/// A [silent](Self::silent) feed delivers nothing, as a forge that never answers.
/// It says each question that was answered, or refused to the one who waits, which took no time and has no known cost.
///
/// A clone is the same feed, so a test keeps one while review uses another.
#[derive(Clone)]
pub struct MemoryFeed {
    shared: Arc<Shared>,
}

struct Shared {
    host: ForgeHost,
    forge: Mutex<Forge>,
    delivered: Queue<Result<FeedNews, FeedError>>,
    answers: watch::Sender<Answers>,
}

/// When the forge answers a question that someone waits for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answers {
    AtOnce,
    /// Not until it is told to.
    Later,
}

struct Forge {
    pull_requests: Vec<PullRequestSummary>,
    working: bool,
    silent: bool,
    /// The pull requests that review last said someone looks at.
    looked_at: BTreeSet<PullRequestId>,
    merged: BTreeMap<ChangeId, Vec<MergedPullRequest>>,
    unmerged: BTreeMap<ChangeId, Unmerged>,
    /// The branches that review last said to look for merges of.
    looked_for: BTreeSet<ChangeId>,
    /// The branches that it was asked after because someone waits, in that order.
    asked_after: Vec<ChangeId>,
    items: Vec<ForgeItem>,
    texts: BTreeMap<(Repository, ItemNumber), ItemText>,
    contents: BTreeMap<PullRequestId, ForgeContent>,
    /// The pull requests whose content it was asked for, in that order.
    read: Vec<PullRequestId>,
    /// The numbers that it was asked to look up, in that order.
    looked_up: Vec<ItemNumber>,
    /// The words that it was asked to look for in titles, in that order.
    searched: Vec<TitleWords>,
    /// How often it was asked for its open pull requests.
    rounds: u32,
    stands: MergeStands,
    /// What it says of the next merge in place of merging.
    refuses: Option<NotMerged>,
    /// The merges that were sent to it, in that order.
    merges: Vec<(PullRequestId, CommitId)>,
}

impl Forge {
    /// What it says of the branch of `change`.
    fn merged_from(&self, change: &ChangeId) -> MergedBranch {
        MergedBranch {
            change: change.clone(),
            pull_requests: self.merged.get(change).cloned().unwrap_or_default(),
            unmerged: self.unmerged.get(change).cloned(),
        }
    }
}

impl MemoryFeed {
    /// The forge of `host`, with these open pull requests.
    pub fn new(
        host: ForgeHost,
        pull_requests: impl IntoIterator<Item = PullRequestSummary>,
    ) -> Self {
        Self::with(host, pull_requests.into_iter().collect(), false)
    }

    /// A forge that never answers.
    pub fn silent(host: ForgeHost) -> Self {
        Self::with(host, Vec::new(), true)
    }

    fn with(host: ForgeHost, pull_requests: Vec<PullRequestSummary>, silent: bool) -> Self {
        Self {
            shared: Arc::new(Shared {
                host,
                forge: Mutex::new(Forge {
                    pull_requests,
                    working: false,
                    silent,
                    looked_at: BTreeSet::new(),
                    merged: BTreeMap::new(),
                    unmerged: BTreeMap::new(),
                    looked_for: BTreeSet::new(),
                    asked_after: Vec::new(),
                    items: Vec::new(),
                    texts: BTreeMap::new(),
                    contents: BTreeMap::new(),
                    read: Vec::new(),
                    looked_up: Vec::new(),
                    searched: Vec::new(),
                    rounds: 0,
                    stands: MergeStands::Ready {
                        checks: ChecksAtMerge::Passed,
                        reviews: ReviewsAtMerge::NoneAgainst,
                    },
                    refuses: None,
                    merges: Vec::new(),
                }),
                delivered: Queue::new(),
                answers: watch::Sender::new(Answers::AtOnce),
            }),
        }
    }

    /// The forge has these open pull requests from now on. They are delivered at once while the feed works.
    pub fn set(&self, pull_requests: impl IntoIterator<Item = PullRequestSummary>) {
        let mut forge = self.forge();
        forge.pull_requests = pull_requests.into_iter().collect();
        if forge.working {
            self.deliver(&forge, None);
        }
    }

    /// The forge has merged this pull request from the branch of `change`. It is said when the feed next answers.
    pub fn merge(&self, change: ChangeId, merged: MergedPullRequest) {
        self.forge().merged.entry(change).or_default().push(merged);
    }

    /// Each of its open pull requests can be merged, or not, from now on.
    pub fn hold_stands(&self, stands: MergeStands) {
        self.forge().stands = stands;
    }

    /// The next merge that is sent to it ends so, and merges nothing.
    pub fn refuse_merge(&self, error: NotMerged) {
        self.forge().refuses = Some(error);
    }

    /// The merges that were sent to it, each with the head that it named, in that order.
    pub fn merges(&self) -> Vec<(PullRequestId, CommitId)> {
        self.forge().merges.clone()
    }

    /// The branches that review last said to look for merges of.
    pub fn looked_for(&self) -> Vec<ChangeId> {
        self.forge().looked_for.iter().cloned().collect()
    }

    /// The pull request of the branch of `change` that was not merged, from now on. It is said when the feed next
    /// answers.
    pub fn hold_unmerged(&self, change: ChangeId, unmerged: Unmerged) {
        self.forge().unmerged.insert(change, unmerged);
    }

    /// The branches that review asked after because someone waits for the answer, in that order.
    pub fn asked_after(&self) -> Vec<ChangeId> {
        self.forge().asked_after.clone()
    }

    /// The forge has this pull request or issue, for whoever looks its number up.
    pub fn hold_item(&self, item: ForgeItem) {
        self.forge().items.push(item);
    }

    /// What has `number` in `repository` says `text`, for whoever asks for it.
    pub fn hold_text(&self, repository: Repository, number: ItemNumber, text: ItemText) {
        self.forge().texts.insert((repository, number), text);
    }

    /// The forge says `content` of `pull_request` from now on, for whoever asks. Of one that it was told nothing of, it says
    /// that it has no such pull request.
    pub fn hold_content(&self, pull_request: PullRequestId, content: ForgeContent) {
        self.forge().contents.insert(pull_request, content);
    }

    /// The pull requests that review asked the content of, in that order.
    pub fn contents_read(&self) -> Vec<PullRequestId> {
        self.forge().read.clone()
    }

    /// The numbers that review looked up because someone waits for the answer, in that order.
    pub fn looked_up(&self) -> Vec<ItemNumber> {
        self.forge().looked_up.clone()
    }

    /// The words that review looked for in titles because someone waits for the answer, in that order.
    pub fn searched(&self) -> Vec<TitleWords> {
        self.forge().searched.clone()
    }

    /// Resolves once the forge answers those who wait.
    async fn answers(&self) {
        // The feed holds its own sender, so the channel is open.
        let _ = self
            .shared
            .answers
            .subscribe()
            .wait_for(|answers| *answers == Answers::AtOnce)
            .await;
    }

    /// Whoever asks after one branch waits from now on, until the forge [answers](Self::answer).
    pub fn hold_answers(&self) {
        self.shared.answers.send_replace(Answers::Later);
    }

    /// The forge answers everyone who waits, and at once from now on.
    pub fn answer(&self) {
        self.shared.answers.send_replace(Answers::AtOnce);
    }

    /// The pull requests that review last said someone looks at.
    pub fn looked_at(&self) -> Vec<PullRequestId> {
        self.forge().looked_at.iter().cloned().collect()
    }

    /// The next question to the forge fails with `error`, whatever it asks.
    pub fn fail(&self, error: FeedError) {
        self.shared.delivered.push(Err(error));
    }

    /// Whether review last told it to work.
    pub fn is_working(&self) -> bool {
        self.forge().working
    }

    /// How often it was asked for its open pull requests.
    pub fn rounds(&self) -> u32 {
        self.forge().rounds
    }

    fn asked(&self, forge: &mut Forge, because: AskedBecause) {
        forge.rounds += 1;
        self.deliver(forge, Some(because));
    }

    /// Delivers the whole list, and what was merged. `because` is why the forge was asked, and `None` when it tells by
    /// itself.
    fn deliver(&self, forge: &Forge, because: Option<AskedBecause>) {
        if forge.silent {
            return;
        }
        if let Some(because) = because {
            self.say_question(ForgeQuestion::PullRequests, because, ANSWERED);
        }
        self.shared
            .delivered
            .push(Ok(FeedNews::PullRequests(Delivery {
                host: self.shared.host.clone(),
                pull_requests: forge.pull_requests.clone(),
            })));
        self.say_what_was_merged(forge, &forge.looked_for, because);
    }

    fn say_what_was_merged(
        &self,
        forge: &Forge,
        branches: &BTreeSet<ChangeId>,
        because: Option<AskedBecause>,
    ) {
        if forge.silent || branches.is_empty() {
            return;
        }
        if let Some(because) = because {
            let question = ForgeQuestion::Merges {
                branches: branches.len(),
            };
            self.say_question(question, because, ANSWERED);
        }
        let branches = branches
            .iter()
            .map(|change| forge.merged_from(change))
            .collect();
        self.shared.delivered.push(Ok(FeedNews::Merges(MergesFound {
            host: self.shared.host.clone(),
            branches,
        })));
    }

    fn say_question(&self, question: ForgeQuestion, because: AskedBecause, outcome: AskOutcome) {
        self.shared.delivered.push(Ok(FeedNews::Asked(ForgeAsked {
            host: self.shared.host.clone(),
            question,
            because,
            took: TimeDelta::zero(),
            outcome,
        })));
    }

    /// Whether the forge answers `question` for the one who waits, which it says either way.
    fn answers_to(
        &self,
        forge: &Forge,
        question: ForgeQuestion,
        because: AskedBecause,
    ) -> exn::Result<(), FeedError> {
        let (outcome, answers) = if forge.silent {
            let no_answer = AskOutcome::Unreachable { points: None };
            (no_answer, Err(Exn::new(is_silent())))
        } else {
            (ANSWERED, Ok(()))
        };
        self.say_question(question, because, outcome);
        answers
    }

    fn forge(&self) -> MutexGuard<'_, Forge> {
        self.shared
            .forge
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// A forge in memory names no cost.
const ANSWERED: AskOutcome = AskOutcome::Answered { points: None };

fn is_silent() -> FeedError {
    FeedError::Unreachable {
        reason: "the forge is silent".into(),
    }
}

impl PullRequestFeed for MemoryFeed {
    async fn work(&self) {
        let mut forge = self.forge();
        if !std::mem::replace(&mut forge.working, true) {
            self.asked(&mut forge, AskedBecause::BeganToWork);
        }
    }

    async fn rest(&self) {
        self.forge().working = false;
    }

    async fn look_at(&self, pull_requests: Vec<PullRequestId>) {
        let mut forge = self.forge();
        let looked_at: BTreeSet<PullRequestId> = pull_requests.into_iter().collect();
        let joined = !looked_at.is_subset(&forge.looked_at);
        forge.looked_at = looked_at;
        if joined {
            self.asked(&mut forge, AskedBecause::PullRequestLookedAt);
        }
    }

    async fn look_for_merges(&self, branches: Vec<ChangeId>) {
        let mut forge = self.forge();
        let branches: BTreeSet<ChangeId> = branches.into_iter().collect();
        let joined = branches.difference(&forge.looked_for).cloned().collect();
        forge.looked_for = branches;
        if forge.working {
            self.say_what_was_merged(&forge, &joined, Some(AskedBecause::BranchesJoined));
        }
    }

    async fn merged_from(
        &self,
        branches: Vec<ChangeId>,
    ) -> exn::Result<Vec<MergedBranch>, FeedError> {
        self.forge().asked_after.extend(branches.iter().cloned());
        self.answers().await;
        let forge = self.forge();
        let question = ForgeQuestion::Merges {
            branches: branches.len(),
        };
        self.answers_to(&forge, question, AskedBecause::SomebodyWaits)?;
        Ok(branches
            .iter()
            .map(|change| forge.merged_from(change))
            .collect())
    }

    async fn items(
        &self,
        number: ItemNumber,
        repositories: Vec<Repository>,
    ) -> exn::Result<BTreeMap<Repository, Option<ForgeItem>>, FeedError> {
        self.forge().looked_up.push(number);
        self.answers().await;
        let forge = self.forge();
        let question = ForgeQuestion::Number {
            number,
            repositories: repositories.len(),
        };
        self.answers_to(&forge, question, AskedBecause::SomebodyWaits)?;
        let in_each = repositories.into_iter().map(|repository| {
            let mut items = forge.items.iter();
            let item = items.find(|it| it.number == number && it.repository == repository);
            let item = item.cloned();
            (repository, item)
        });
        Ok(in_each.collect())
    }

    async fn titles(
        &self,
        words: TitleWords,
        repositories: Vec<Repository>,
    ) -> exn::Result<FoundTitles, FeedError> {
        self.forge().searched.push(words.clone());
        self.answers().await;
        let forge = self.forge();
        let question = ForgeQuestion::Titles {
            repositories: repositories.len(),
        };
        self.answers_to(&forge, question, AskedBecause::SomebodyWaits)?;
        let is_meant =
            |it: &&ForgeItem| repositories.contains(&it.repository) && words.are_in(&it.title);
        Ok(FoundTitles {
            items: forge.items.iter().filter(is_meant).cloned().collect(),
            extent: Extent::Everything,
        })
    }

    async fn item_text(
        &self,
        number: ItemNumber,
        repository: Repository,
    ) -> exn::Result<Option<ItemText>, FeedError> {
        self.answers().await;
        let forge = self.forge();
        let question = ForgeQuestion::Text {
            number,
            repository: repository.clone(),
        };
        self.answers_to(&forge, question, AskedBecause::SomebodyWaits)?;
        Ok(forge.texts.get(&(repository, number)).cloned())
    }

    async fn ask_now(&self) {
        self.asked(&mut self.forge(), AskedBecause::ToldToAsk);
    }

    async fn next(&self) -> exn::Result<FeedNews, FeedError> {
        self.shared.delivered.next().await.map_err(Exn::new)
    }
}

impl PullRequestContent for MemoryFeed {
    async fn content(
        &self,
        pull_request: PullRequestId,
    ) -> exn::Result<ForgeContent, ContentError> {
        self.forge().read.push(pull_request.clone());
        self.answers().await;
        let forge = self.forge();
        if let Ok(number) = ItemNumber::new(pull_request.number.get()) {
            let question = ForgeQuestion::Content {
                number,
                repository: pull_request.repository.clone(),
            };
            self.answers_to(&forge, question, AskedBecause::PullRequestLookedAt)
                .map_err(|error| {
                    let on_top = ContentError::NotAnswered {
                        error: (*error).clone(),
                    };
                    error.raise(on_top)
                })?;
        }
        let content = forge.contents.get(&pull_request).cloned();
        content.ok_or_else(|| Exn::new(ContentError::NoPullRequest))
    }
}

impl PullRequestMerge for MemoryFeed {
    async fn mergeable(&self, pull_request: PullRequestId) -> Result<Mergeable, MergeableError> {
        self.answers().await;
        let forge = self.forge();
        if forge.silent {
            return Err(MergeableError::NotAnswered { error: is_silent() });
        }
        let mut open = forge.pull_requests.iter();
        let open = open.find(|it| it.id() == pull_request);
        let open = open.ok_or(MergeableError::NoPullRequest)?;
        Ok(Mergeable {
            head: open.head_commit.clone(),
            base: open.base.clone(),
            method: MergeMethod::Squash,
            stands: forge.stands.clone(),
        })
    }

    async fn merge(&self, pull_request: PullRequestId, what: MergeWhat) -> Result<(), NotMerged> {
        let MergeWhat {
            head,
            base,
            method: _,
            checks: saw_checks,
            reviews: saw_reviews,
        } = what;
        self.answers().await;
        let mut forge = self.forge();
        let mut open = forge.pull_requests.iter();
        let at = open.position(|it| it.id() == pull_request);
        let at = at.ok_or(NotMerged::NoPullRequest)?;
        let open = &forge.pull_requests[at];
        if open.head_commit != head {
            return Err(NotMerged::AnotherHead);
        }
        if open.base != base {
            let now = open.base.clone();
            return Err(NotMerged::AnotherBase { now });
        }
        match forge.stands.clone() {
            MergeStands::Ready { checks, .. }
                if checks != saw_checks && checks != ChecksAtMerge::Passed =>
            {
                return Err(NotMerged::OtherChecks { now: checks });
            }
            MergeStands::Ready { reviews, .. }
                if reviews != saw_reviews && reviews != ReviewsAtMerge::NoneAgainst =>
            {
                return Err(NotMerged::OtherReviews { now: reviews });
            }
            MergeStands::Ready { .. } => {}
            MergeStands::Merged => return Err(NotMerged::MergedAlready { head }),
            MergeStands::Stopped { by } => return Err(NotMerged::Stopped { by }),
        }
        forge.merges.push((pull_request, head.clone()));
        if let Some(error) = forge.refuses.take() {
            return Err(error);
        }
        let open = forge.pull_requests.remove(at);
        let change = ChangeId {
            repository: open.repository,
            branch: open.head,
        };
        let merged = MergedPullRequest {
            number: open.number,
            head,
            // A forge in memory has no clock.
            at: open.updated_at,
            details: Some(MergedDetails {
                title: open.title,
                base: open.base,
                url: open.url,
            }),
        };
        forge.merged.entry(change).or_default().push(merged);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use komrade_review::{BranchName, Checks, CommitId, Concern, FetchSource, PullRequestNumber};

    use super::*;

    fn host() -> ForgeHost {
        ForgeHost::new("example.com").unwrap()
    }

    const WIDGETS: &str = "example.com/acme/widgets";

    fn pull_request(number: u64) -> PullRequestSummary {
        PullRequestSummary {
            repository: WIDGETS.parse().unwrap(),
            number: PullRequestNumber::new(number).unwrap(),
            title: format!("change {number}"),
            author: "someone".into(),
            draft: false,
            head: BranchName::new(&format!("feature/{number}")).unwrap(),
            head_commit: CommitId::new(&"1".repeat(40)).unwrap(),
            base: BranchName::new("main").unwrap(),
            from_fork: false,
            checks: Checks::default(),
            updated_at: chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap(),
            url: format!("https://{WIDGETS}/pull/{number}"),
            concern: Some(Concern::OpenedByMe),
            fetch: FetchSource {
                address: format!("https://{WIDGETS}.git"),
                head_ref: format!("refs/pull/{number}/head"),
            },
            stack: None,
        }
    }

    fn delivery(pull_requests: Vec<PullRequestSummary>) -> FeedNews {
        FeedNews::PullRequests(Delivery {
            host: host(),
            pull_requests,
        })
    }

    /// What the feed brings next, after the questions that it says it was asked.
    async fn brought(feed: &MemoryFeed) -> Result<FeedNews, FeedError> {
        loop {
            match feed.next().await {
                Ok(FeedNews::Asked(_)) => {}
                Ok(news) => return Ok(news),
                Err(error) => return Err((*error).clone()),
            }
        }
    }

    #[tokio::test]
    async fn a_feed_says_what_it_was_asked_before_what_it_brings_and_nothing_of_what_it_tells_by_itself()
     {
        let feed = MemoryFeed::new(host(), []);
        let change = ChangeId {
            repository: WIDGETS.parse().unwrap(),
            branch: BranchName::new("feature/1").unwrap(),
        };
        let asked = |question, because| {
            FeedNews::Asked(ForgeAsked {
                host: host(),
                question,
                because,
                took: TimeDelta::zero(),
                outcome: ANSWERED,
            })
        };
        let of_one_branch = || ForgeQuestion::Merges { branches: 1 };

        feed.work().await;
        feed.look_for_merges(vec![change.clone()]).await;
        let mut said = Vec::new();
        for _ in 0..4 {
            said.push(feed.next().await.unwrap());
        }
        assert_eq!(
            said[0],
            asked(ForgeQuestion::PullRequests, AskedBecause::BeganToWork)
        );
        assert_eq!(said[1], delivery(Vec::new()));
        assert_eq!(
            said[2],
            asked(of_one_branch(), AskedBecause::BranchesJoined)
        );
        assert!(matches!(said[3], FeedNews::Merges(_)), "{said:?}");

        feed.set([pull_request(1)]);
        let told = [feed.next().await.unwrap(), feed.next().await.unwrap()];
        assert_eq!(told[0], delivery(vec![pull_request(1)]));
        assert!(matches!(told[1], FeedNews::Merges(_)), "{told:?}");

        feed.merged_from(vec![change]).await.unwrap();
        assert_eq!(
            feed.next().await.unwrap(),
            asked(of_one_branch(), AskedBecause::SomebodyWaits)
        );
    }

    #[tokio::test]
    async fn a_resting_feed_delivers_its_forge_once_it_works_and_each_new_list_after() {
        let feed = MemoryFeed::new(host(), [pull_request(1)]);
        feed.set([pull_request(2)]);

        feed.work().await;
        feed.work().await;
        feed.set([pull_request(3)]);

        assert_eq!(
            brought(&feed).await.unwrap(),
            delivery(vec![pull_request(2)])
        );
        assert_eq!(
            brought(&feed).await.unwrap(),
            delivery(vec![pull_request(3)])
        );
    }

    #[tokio::test]
    async fn a_feed_that_rests_delivers_only_when_it_is_asked_now() {
        let feed = MemoryFeed::new(host(), []);
        feed.work().await;
        brought(&feed).await.unwrap();

        feed.rest().await;
        feed.set([pull_request(1)]);
        feed.set([pull_request(2)]);
        feed.ask_now().await;

        assert_eq!(
            brought(&feed).await.unwrap(),
            delivery(vec![pull_request(2)])
        );
    }

    #[tokio::test]
    async fn a_pull_request_that_someone_starts_to_look_at_is_delivered_again_and_the_same_set_is_not()
     {
        let feed = MemoryFeed::new(host(), [pull_request(1), pull_request(2)]);
        let (first, second) = (pull_request(1).id(), pull_request(2).id());

        feed.look_at(vec![first.clone()]).await;
        feed.look_at(vec![first.clone()]).await;
        feed.look_at(vec![second.clone(), first.clone()]).await;
        feed.look_at(vec![second.clone()]).await;
        feed.ask_now().await;

        let whole = delivery(vec![pull_request(1), pull_request(2)]);
        // One delivery for each pull request that joined, and the last one for being asked.
        for _ in 0..3 {
            assert_eq!(brought(&feed).await.unwrap(), whole);
        }
        assert_eq!(feed.looked_at(), [second]);
        feed.fail(FeedError::NotSignedIn);
        assert_eq!(brought(&feed).await.unwrap_err(), FeedError::NotSignedIn);
    }

    #[tokio::test]
    async fn a_failure_is_handed_over_in_its_turn() {
        let feed = MemoryFeed::new(host(), []);
        let unreachable = FeedError::Unreachable {
            reason: "the network is down".into(),
        };

        feed.fail(unreachable.clone());

        assert_eq!(brought(&feed).await.unwrap_err(), unreachable);
    }
}
