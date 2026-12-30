//! One Forgejo, asked over HTTP.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use futures::{StreamExt, TryStreamExt, future, stream};
use komrade_kernel::{ItemNumber, Repository};
use komrade_review::{
    ChangeId, Checks, Concern, Extent, FeedError, ForgeHost, ForgeItem, FoundTitles, ItemText,
    MergedBranch, PullRequestSummary, TitleWords,
};
use reqwest::Url;
use reqwest::header::{AUTHORIZATION, HeaderMap, RETRY_AFTER, USER_AGENT};
use serde::de::DeserializeOwned;

use crate::answer::{CombinedStatus, Issue, Pull, Refs, Response, Said, User, not_allowed};
use crate::words::{OfBranch, checks, head_ref, repository};

/// How one Forgejo is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgejoConfig {
    /// The host that the remotes of its repositories name.
    pub host: ForgeHost,
    /// Where it is served, with its port and its path when it has them: `https://home.lan/git`.
    pub address: String,
    /// The most open pull requests that are read: `review.pull_request_limit`.
    pub pull_request_limit: usize,
    /// How many pull requests of a repository are read to find those of some branches, the ones that changed last. No
    /// question asks for those of one branch: the oldest Forgejo that is supported has none.
    pub recent_pull_requests: usize,
    /// How many of those that were merged from one branch are named, the ones that changed last: a name such as `develop`
    /// can have had any number of them, and each one is a request.
    pub merges_per_branch: usize,
    /// How many titles one search brings.
    pub titles_per_search: usize,
    /// How many requests are with it at once.
    pub at_once: usize,
    /// How long one answer may take.
    pub timeout: Duration,
    /// How long connecting may take of that.
    pub connect_timeout: Duration,
    /// How long to wait when it asks to wait and names no time.
    pub wait_when_unsaid: Duration,
}

impl ForgejoConfig {
    /// The Forgejo at `https://<host>`.
    pub fn new(host: ForgeHost) -> Self {
        Self {
            address: format!("https://{host}"),
            host,
            pull_request_limit: 200,
            recent_pull_requests: 100,
            merges_per_branch: 10,
            titles_per_search: 20,
            at_once: 6,
            timeout: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(10),
            wait_when_unsaid: Duration::from_secs(60),
        }
    }
}

/// What a Forgejo knows me by. No `Debug` and no error says it.
#[derive(Clone, PartialEq, Eq)]
pub struct ForgejoToken(String);

impl ForgejoToken {
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }
}

impl fmt::Debug for ForgejoToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForgejoToken(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgejoClientError {
    #[error("`{address}` is no address of a Forgejo: it begins with `https://` or `http://`")]
    NoAddress { address: String },
    #[error("the HTTP client cannot be set up: {reason}")]
    NoHttpClient { reason: String },
}

/// One Forgejo as its token sees it. It opens no connection until it is asked something.
pub struct ForgejoClient {
    config: ForgejoConfig,
    api: Url,
    token: ForgejoToken,
    http: reqwest::Client,
}

/// The most entries that a Forgejo puts on one page, unless its admin set it lower. It cuts a page down to that and does
/// not say so.
const PAGE_SIZE: usize = 50;

const TOTAL_COUNT: &str = "x-total-count";

const AGENT: &str = concat!("komrade/", env!("CARGO_PKG_VERSION"));

type Query<'a> = [(&'a str, &'a str)];

impl ForgejoClient {
    /// # Errors
    ///
    /// The case of [`ForgejoClientError`] that keeps it from being asked at all.
    pub fn new(config: ForgejoConfig, token: ForgejoToken) -> Result<Self, ForgejoClientError> {
        let api = Url::parse(&config.address).ok();
        let mut api = api
            .filter(|url| matches!(url.scheme(), "https" | "http"))
            .ok_or_else(|| ForgejoClientError::NoAddress {
                address: config.address.clone(),
            })?;
        if let Ok(mut path) = api.path_segments_mut() {
            path.pop_if_empty().extend(["api", "v1"]);
        }
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .connect_timeout(config.connect_timeout)
            .build()
            .map_err(|error| ForgejoClientError::NoHttpClient {
                reason: error.to_string(),
            })?;
        Ok(Self {
            config,
            api,
            token,
            http,
        })
    }

    /// The open pull requests that I opened, and those that ask for my review by my name, each with how its checks stand.
    /// Mine come first, and a list has the one that was opened last first.
    ///
    /// # Errors
    ///
    /// The case of [`FeedError`] for which the whole is not known: a part of it is no answer.
    pub async fn concerning_me(&self) -> Result<Vec<PullRequestSummary>, FeedError> {
        let me: User = self
            .get(&["user"], &[])
            .await?
            .value()
            .ok_or_else(not_allowed)?;
        let (opened, asking) = future::try_join(
            self.open_ones("created"),
            self.open_ones("review_requested"),
        )
        .await?;
        // Forgejo leaves `created` out of its search when it does not know who asks, and says nothing of it.
        let opened = opened.into_iter().filter(|it| it.was_opened_by(&me.login));
        let opened = opened.map(|it| (it, Concern::OpenedByMe));
        let asking = asking.into_iter().map(|it| (it, Concern::AsksMyReview));
        let listed = opened.chain(asking).take(self.config.pull_request_limit);

        let read: Vec<Read> = stream::iter(listed)
            .map(|(issue, concern)| self.whole(issue, concern, &me.login))
            .buffered(self.config.at_once)
            .try_collect()
            .await?;
        let none_may_be_read =
            !read.is_empty() && read.iter().all(|it| matches!(it, Read::NotAllowed));
        if none_may_be_read {
            return Err(not_allowed());
        }
        let summaries = read.into_iter().filter_map(|it| match it {
            Read::Whole(summary) => Some(*summary),
            Read::NotAllowed | Read::OfNoConcern => None,
        });
        Ok(summaries.collect())
    }

    /// The open pull requests of every repository for which `filter` holds of me, without their branches.
    async fn open_ones(&self, filter: &str) -> Result<Vec<Issue>, FeedError> {
        let query = [("type", "pulls"), ("state", "open"), (filter, "true")];
        let path = ["repos", "issues", "search"];
        let found = self.pages(&path, &query, self.config.pull_request_limit);
        found.await?.value().ok_or_else(not_allowed)
    }

    /// `issue` as a whole pull request, when it is still open and concerns `me` by name.
    async fn whole(&self, issue: Issue, concern: Concern, me: &str) -> Result<Read, FeedError> {
        let host = &self.config.host;
        let of = issue
            .repository
            .and_then(|it| repository(host, &it.full_name));
        let Some(of) = of else {
            return Ok(Read::OfNoConcern);
        };
        let pull: Pull = match self.pull(&of, issue.number).await? {
            Said::Value { value, .. } => value,
            Said::NotThere => return Ok(Read::OfNoConcern),
            Said::NotAllowed => return Ok(Read::NotAllowed),
        };
        let concerns_me = match concern {
            Concern::OpenedByMe => true,
            Concern::AsksMyReview => pull.asks(me),
        };
        if !pull.is_open() || !concerns_me {
            return Ok(Read::OfNoConcern);
        }
        let Some(mut summary) = pull.summary(host, concern) else {
            return Ok(Read::OfNoConcern);
        };
        summary.checks = self.checks(&of, summary.head_commit.as_str()).await?;
        Ok(Read::Whole(Box::new(summary)))
    }

    async fn pull(&self, of: &Repository, number: u64) -> Result<Said<Pull>, FeedError> {
        let number = number.to_string();
        let path = ["repos", of.owner(), of.name(), "pulls", &number];
        self.get(&path, &[]).await
    }

    /// How the checks of `commit` stand, over every page of them.
    async fn checks(&self, of: &Repository, commit: &str) -> Result<Checks, FeedError> {
        let path = ["repos", of.owner(), of.name(), "commits", commit, "status"];
        let mut statuses = Vec::new();
        for number in 1.. {
            let page = self.page::<CombinedStatus>(&path, &[], number).await?;
            let Said::Value { value, total } = page else {
                break;
            };
            let on_page = value.statuses.unwrap_or_default();
            let is_empty = on_page.is_empty();
            statuses.extend(on_page);
            if is_empty || total.is_some_and(|total| statuses.len() >= total) {
                break;
            }
        }
        Ok(checks(&statuses))
    }

    /// What was merged from each of `branches`, with the one that was not. A branch of a repository that is not there, or
    /// that I may not read, is not in the answer. A merge is not known that is older than the
    /// [pull requests that are read](ForgejoConfig::recent_pull_requests).
    ///
    /// # Errors
    ///
    /// The case of [`FeedError`] for which the whole is not known.
    pub async fn merged_from(&self, branches: &[ChangeId]) -> Result<Vec<MergedBranch>, FeedError> {
        let mut of_each = BTreeMap::<&Repository, Vec<&ChangeId>>::new();
        for change in branches {
            of_each.entry(&change.repository).or_default().push(change);
        }
        let found: Vec<Vec<MergedBranch>> = stream::iter(of_each)
            .map(|(repository, changes)| self.merged_in(repository, changes))
            .buffered(self.config.at_once)
            .try_collect()
            .await?;
        Ok(found.into_iter().flatten().collect())
    }

    async fn merged_in(
        &self,
        of: &Repository,
        changes: Vec<&ChangeId>,
    ) -> Result<Vec<MergedBranch>, FeedError> {
        let path = ["repos", of.owner(), of.name(), "pulls"];
        let query = [("state", "all"), ("sort", "recentupdate")];
        let recent = self.pages(&path, &query, self.config.recent_pull_requests);
        let Some(pulls) = recent.await?.value() else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for change in changes {
            let of_branch = OfBranch::of(change, &pulls);
            let mut merged = Vec::new();
            for pull in of_branch.merged().take(self.config.merges_per_branch) {
                // Without its ref nobody knows what was merged, and nothing is taken for merged that was not found.
                let at = self.commit_of(of, &head_ref(pull.number)).await?;
                merged.extend(at.and_then(|at| pull.merged(&at)));
            }
            found.push(of_branch.with(merged));
        }
        Ok(found)
    }

    /// The commit that `git_ref` is at in `of`.
    async fn commit_of(&self, of: &Repository, git_ref: &str) -> Result<Option<String>, FeedError> {
        let mut path = vec!["repos", of.owner(), of.name(), "git"];
        path.extend(git_ref.split('/'));
        let refs = self.get::<Refs>(&path, &[]).await?.value();
        Ok(refs.and_then(|refs| refs.commit_of(git_ref)))
    }

    /// What has `number` in each of `repositories`. One that is not there, or that I may not read, is not in the answer.
    ///
    /// # Errors
    ///
    /// The case of [`FeedError`] for which the whole is not known.
    pub async fn items(
        &self,
        number: ItemNumber,
        repositories: &[Repository],
    ) -> Result<BTreeMap<Repository, Option<ForgeItem>>, FeedError> {
        let found: Vec<_> = stream::iter(repositories)
            .map(|repository| self.item(number, repository))
            .buffered(self.config.at_once)
            .try_collect()
            .await?;
        Ok(found.into_iter().flatten().collect())
    }

    async fn item(
        &self,
        number: ItemNumber,
        of: &Repository,
    ) -> Result<Option<(Repository, Option<ForgeItem>)>, FeedError> {
        match self.issue(number, of).await? {
            Said::Value { value, .. } => {
                let item = self.with_branches(value, of).await?;
                Ok(item.map(|item| (of.clone(), Some(item))))
            }
            Said::NotAllowed => Ok(None),
            // Nothing has the number, or the whole repository is not there for me.
            Said::NotThere => {
                let path = ["repos", of.owner(), of.name()];
                let is_there = self.get::<serde::de::IgnoredAny>(&path, &[]).await?;
                Ok(is_there.value().map(|_| (of.clone(), None)))
            }
        }
    }

    /// The pull request or the issue that has `number` in `of`: they share their numbers.
    async fn issue(&self, number: ItemNumber, of: &Repository) -> Result<Said<Issue>, FeedError> {
        let number = number.get().to_string();
        let path = ["repos", of.owner(), of.name(), "issues", &number];
        self.get(&path, &[]).await
    }

    /// `issue` with its branches, which are asked for when it is a pull request.
    async fn with_branches(
        &self,
        issue: Issue,
        of: &Repository,
    ) -> Result<Option<ForgeItem>, FeedError> {
        if issue.pull_request.is_none() {
            return Ok(issue.into_issue(of.clone()));
        }
        let pull = self.pull(of, issue.number).await?.value();
        Ok(pull.and_then(|pull| pull.into_item(of.clone())))
    }

    /// The open pull requests and issues of `repositories` whose titles have `words`, what changed last first.
    ///
    /// # Errors
    ///
    /// The case of [`FeedError`] for which the whole is not known.
    pub async fn titles(
        &self,
        words: &TitleWords,
        repositories: &[Repository],
    ) -> Result<FoundTitles, FeedError> {
        let found: Vec<_> = stream::iter(repositories)
            .map(|repository| self.titles_in(words, repository))
            .buffered(self.config.at_once)
            .try_collect()
            .await?;
        let mut extent = Extent::Everything;
        let mut titled = Vec::new();
        for (repository, issues, of_these) in found {
            if of_these == Extent::Newest {
                extent = Extent::Newest;
            }
            titled.extend(issues.into_iter().map(|issue| (repository, issue)));
        }
        titled.sort_by_key(|(_, issue)| std::cmp::Reverse(issue.updated_at));
        if titled.len() > self.config.titles_per_search {
            titled.truncate(self.config.titles_per_search);
            extent = Extent::Newest;
        }
        let items: Vec<_> = stream::iter(titled)
            .map(|(repository, issue)| self.with_branches(issue, repository))
            .buffered(self.config.at_once)
            .try_collect()
            .await?;
        Ok(FoundTitles {
            items: items.into_iter().flatten().collect(),
            extent,
        })
    }

    /// Those of the first page in `of`, and whether there may be more.
    async fn titles_in<'a>(
        &self,
        words: &TitleWords,
        of: &'a Repository,
    ) -> Result<(&'a Repository, Vec<Issue>, Extent), FeedError> {
        let path = ["repos", of.owner(), of.name(), "issues"];
        let words_of_it = words.as_slice().join(" ");
        let query = [("state", "open"), ("q", &words_of_it)];
        let page = self.page::<Option<Vec<Issue>>>(&path, &query, 1).await?;
        let (issues, total) = match page {
            Said::Value { value, total } => (value.unwrap_or_default(), total),
            Said::NotThere | Said::NotAllowed => (Vec::new(), None),
        };
        let extent = if total.unwrap_or(0) > issues.len() {
            Extent::Newest
        } else {
            Extent::Everything
        };
        // Forgejo looks in the texts and the comments too, and takes a word for one that is much like it.
        let has_the_words = |issue: &Issue| issue.is_open() && words.are_in(&issue.title);
        let issues = issues.into_iter().filter(has_the_words).collect();
        Ok((of, issues, extent))
    }

    /// The text of what has `number` in `repository`, or `None` when nothing that I may read has it.
    ///
    /// # Errors
    ///
    /// The case of [`FeedError`] for which it is not known.
    pub async fn item_text(
        &self,
        number: ItemNumber,
        repository: &Repository,
    ) -> Result<Option<ItemText>, FeedError> {
        let issue = self.issue(number, repository).await?.value();
        Ok(issue.map(|issue| ItemText::new(issue.body.unwrap_or_default())))
    }

    /// The entries of the list at `path`, page after page, `most` of them.
    async fn pages<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &Query<'_>,
        most: usize,
    ) -> Result<Said<Vec<T>>, FeedError> {
        let (mut read, mut entries) = (0, Vec::new());
        for number in 1.. {
            // One that Forgejo could not put together is `null`.
            let page = self.page::<Option<Vec<Option<T>>>>(path, query, number);
            let (page, total) = match page.await? {
                Said::Value { value, total } => (value.unwrap_or_default(), total),
                Said::NotThere => return Ok(Said::NotThere),
                Said::NotAllowed => return Ok(Said::NotAllowed),
            };
            read += page.len();
            let was_last = page.is_empty() || total.is_some_and(|total| read >= total);
            entries.extend(page.into_iter().flatten());
            if was_last || entries.len() >= most {
                break;
            }
        }
        entries.truncate(most);
        Ok(Said::Value {
            value: entries,
            total: None,
        })
    }

    async fn page<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &Query<'_>,
        number: usize,
    ) -> Result<Said<T>, FeedError> {
        let (limit, number) = (PAGE_SIZE.to_string(), number.to_string());
        let mut query = query.to_vec();
        query.extend([("limit", limit.as_str()), ("page", number.as_str())]);
        self.get(path, &query).await
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &Query<'_>,
    ) -> Result<Said<T>, FeedError> {
        let mut url = self.api.clone();
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.extend(path);
        }
        let asked = self
            .http
            .get(url)
            .query(query)
            .header(USER_AGENT, AGENT)
            .header(AUTHORIZATION, format!("token {}", self.token.0));
        let answered = asked.send().await.map_err(unanswered)?;
        let header = |headers: &HeaderMap, name: &str| {
            let value = headers.get(name)?.to_str().ok()?;
            Some(value.to_owned())
        };
        let response = Response {
            status: answered.status().as_u16(),
            retry_after: header(answered.headers(), RETRY_AFTER.as_str()),
            total: header(answered.headers(), TOTAL_COUNT),
            body: answered.bytes().await.map_err(unanswered)?.to_vec(),
        };
        response.said(chrono::Utc::now(), self.config.wait_when_unsaid)
    }
}

/// What came of reading one pull request that a list named.
enum Read {
    Whole(Box<PullRequestSummary>),
    /// I may see that it is there, and not the code of its repository.
    NotAllowed,
    /// It was closed meanwhile, asks a team alone, or says something that review has no word for.
    OfNoConcern,
}

/// Why no answer came. The error itself names the address with what was searched for, so it goes nowhere.
#[expect(
    clippy::needless_pass_by_value,
    reason = "it is what `map_err` hands over"
)]
fn unanswered(error: reqwest::Error) -> FeedError {
    // Connecting that took too long is both.
    let reason = if error.is_connect() {
        "no connection to Forgejo"
    } else if error.is_timeout() {
        "Forgejo did not answer in time"
    } else {
        "the request to Forgejo failed"
    };
    FeedError::Unreachable {
        reason: reason.into(),
    }
}
