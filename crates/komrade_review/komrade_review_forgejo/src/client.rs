//! One Forgejo, asked over HTTP.

use std::collections::{BTreeMap, BTreeSet};
use std::pin::pin;

use futures::{StreamExt, TryStreamExt, future, stream};
use komrade_kernel::{ItemNumber, Repository};
use komrade_review::{
    ChangeId, Checks, Concern, Extent, FeedError, ForgeItem, FoundTitles, ItemText, MergedBranch,
    PullRequestSummary, TitleWords,
};
use reqwest::Url;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, RETRY_AFTER, USER_AGENT};
use reqwest::redirect::{Action, Attempt, Policy};
use serde::de::DeserializeOwned;
use tokio::sync::Semaphore;

use crate::answer::{
    CombinedStatus, Entries, Entry, GitRef, Issue, Listed, Page, Pull, Response, Review, Said,
    User, not_allowed,
};
use crate::config::{ForgejoConfig, ForgejoToken, ForgejoTokenError};
use crate::words::{Asks, OfBranch, checks, head_ref, once_each, repository};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgejoClientError {
    #[error("the token cannot be sent: {error}")]
    Token { error: ForgejoTokenError },
    #[error("the HTTP client cannot be set up: {reason}")]
    NoHttpClient { reason: String },
}

/// One Forgejo as its token sees it. It opens no connection until it is asked something.
pub struct ForgejoClient {
    config: ForgejoConfig,
    api: Url,
    signature: HeaderValue,
    http: reqwest::Client,
    /// One place for each request that may be with it at once.
    places: Semaphore,
}

/// The most entries that a Forgejo puts on one page, unless its admin set it lower. It cuts a page down to that and does
/// not say so.
const PAGE_SIZE: usize = 50;

/// The order of a list that begins with what changed last.
const LAST_CHANGED: &str = "recentupdate";

/// How often one request is sent on. A repository that was renamed sends on to its new name.
const SENT_ON: usize = 5;

const TOTAL_COUNT: &str = "x-total-count";

const AGENT: &str = concat!("komrade/", env!("CARGO_PKG_VERSION"));

type Query<'a> = [(&'a str, &'a str)];

impl ForgejoClient {
    /// # Errors
    ///
    /// The case of [`ForgejoClientError`] that keeps it from being asked at all.
    pub fn new(config: ForgejoConfig, token: &ForgejoToken) -> Result<Self, ForgejoClientError> {
        let signature = token.header();
        let signature = signature.map_err(|error| ForgejoClientError::Token { error })?;
        let api = config.address.api();
        let below = api.clone();
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .connect_timeout(config.connect_timeout)
            .redirect(Policy::custom(move |attempt| follow(&below, attempt)))
            .build()
            .map_err(|error| ForgejoClientError::NoHttpClient {
                reason: error.to_string(),
            })?;
        Ok(Self {
            api,
            places: Semaphore::new(config.at_once),
            config,
            signature,
            http,
        })
    }

    /// The open pull requests that I opened, and those that ask for my review by my name, each with how its checks stand.
    /// Mine come first, and of either the one that changed last.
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
        let most = self.config.pull_request_limit;
        let (opened, asking) = future::try_join(
            self.open_ones("created", most),
            // The whole of it: some ask a team alone, and only a look at each says which.
            self.open_ones("review_requested", usize::MAX),
        )
        .await?;
        // Forgejo leaves `created` out of its search when it does not know who asks, and says nothing of it.
        let opened = opened.into_iter().filter(|it| it.was_opened_by(&me.login));
        let opened = opened.map(|it| (it, Concern::OpenedByMe));
        let asking = asking.into_iter().map(|it| (it, Concern::AsksMyReview));
        let listed = once_each(opened.chain(asking), |(issue, _)| issue.key());

        let read = stream::iter(listed)
            .map(|(issue, concern)| self.whole(issue, concern, &me.login))
            .buffered(self.config.at_once);
        let mut read = pin!(read);
        let (mut found, mut refused, mut looked_at) = (Vec::new(), 0, 0);
        while found.len() < most
            && let Some(it) = read.try_next().await?
        {
            looked_at += 1;
            match it {
                Read::Whole(summary) => found.push(*summary),
                Read::NotAllowed => refused += 1,
                Read::OfNoConcern => {}
            }
        }
        if refused > 0 && refused == looked_at {
            return Err(not_allowed());
        }
        Ok(found)
    }

    /// The open pull requests of every repository for which `filter` holds of me, without their branches, `most` of them.
    async fn open_ones(&self, filter: &str, most: usize) -> Result<Vec<Issue>, FeedError> {
        let path = ["repos", "issues", "search"];
        let query = [
            ("type", "pulls"),
            ("state", "open"),
            ("sort", LAST_CHANGED),
            (filter, "true"),
        ];
        let found = self.entries(&path, &query, most).await?;
        found.value().ok_or_else(not_allowed)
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
            Concern::AsksMyReview => match pull.asks(me) {
                Asks::ByName => true,
                Asks::ByNameOrATeam => self.waits_for(&of, issue.number, me).await?,
                Asks::NotByName => false,
            },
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

    /// Whether the pull request `number` waits for a review that it asked of `me` by name. It does when I may not read its
    /// reviews: it names me, and none that waits for me is left out in silence.
    async fn waits_for(&self, of: &Repository, number: u64, me: &str) -> Result<bool, FeedError> {
        let number = number.to_string();
        let path = ["repos", of.owner(), of.name(), "pulls", &number, "reviews"];
        let reviews: Said<Vec<Review>> = self.entries(&path, &[], usize::MAX).await?;
        let reviews = reviews.value();
        Ok(reviews.is_none_or(|reviews| reviews.iter().any(|review| review.is_asked_of(me))))
    }

    /// How the checks of `commit` stand.
    async fn checks(&self, of: &Repository, commit: &str) -> Result<Checks, FeedError> {
        let path = ["repos", of.owner(), of.name(), "commits", commit, "status"];
        let statuses = self.list::<CombinedStatus>(&path, &[], usize::MAX).await?;
        let statuses = statuses.value();
        Ok(statuses.map_or(Checks::NotSaid, |statuses| checks(&statuses)))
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
        let query = [("state", "all"), ("sort", LAST_CHANGED)];
        let recent = self.entries(&path, &query, self.config.recent_pull_requests);
        let Some(pulls): Option<Vec<Pull>> = recent.await?.value() else {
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
        let refs = self.get::<Vec<GitRef>>(&path, &[]).await?.value();
        Ok(refs.and_then(|refs| GitRef::commit_of(git_ref, refs)))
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
        let query = [
            ("state", "open"),
            ("sort", LAST_CHANGED),
            ("q", &words_of_it),
        ];
        let page = self.page::<Option<Vec<Option<Issue>>>>(&path, &query, 1);
        let (issues, total) = match page.await? {
            Said::Value { value, total } => (value.into_entries(), total),
            Said::NotThere | Said::NotAllowed => (Vec::new(), None),
        };
        let extent = if total.unwrap_or(0) > issues.len() {
            Extent::Newest
        } else {
            Extent::Everything
        };
        // Forgejo looks in the texts and the comments too, and takes a word for one that is much like it.
        let has_the_words = |issue: &Issue| issue.is_open() && words.are_in(&issue.title);
        let issues = issues.into_iter().flatten().filter(has_the_words);
        Ok((of, issues.collect(), extent))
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

    /// The entries of the list at `path`, `most` of them. One without an end is an error, and so is one that does not hold
    /// still: what slipped by would count as gone.
    async fn entries<T: DeserializeOwned + Entry>(
        &self,
        path: &[&str],
        query: &Query<'_>,
        most: usize,
    ) -> Result<Said<Vec<T>>, FeedError> {
        let listed = self.list::<Option<Vec<Option<T>>>>(path, query, most);
        let listed = match listed.await? {
            Said::Value { value, .. } => value,
            Said::NotThere => return Ok(Said::NotThere),
            Said::NotAllowed => return Ok(Said::NotAllowed),
        };
        match listed.are {
            Entries::All | Entries::Enough | Entries::NotAll => Ok(Said::Value {
                value: listed.entries,
                total: None,
            }),
            Entries::Moved => Err(FeedError::Unreachable {
                reason: "a list of Forgejo changed each time it was read".into(),
            }),
            Entries::WithoutEnd => Err(FeedError::Unreachable {
                reason: "a list of Forgejo does not end".into(),
            }),
        }
    }

    /// The list at `path` until it has `most` entries, read again once when it changed meanwhile.
    async fn list<P: Page>(
        &self,
        path: &[&str],
        query: &Query<'_>,
        most: usize,
    ) -> Result<Said<Listed<P::Entry>>, FeedError> {
        let listed = self.pages::<P>(path, query, most).await?;
        match listed {
            Said::Value { ref value, .. } if value.are == Entries::Moved => {
                self.pages::<P>(path, query, most).await
            }
            listed => Ok(listed),
        }
    }

    /// The list at `path`, page after page, until it has `most` entries.
    async fn pages<P: Page>(
        &self,
        path: &[&str],
        query: &Query<'_>,
        most: usize,
    ) -> Result<Said<Listed<P::Entry>>, FeedError> {
        let (mut on_pages, mut counted) = (0, None);
        let (mut entries, mut keys) = (Vec::new(), BTreeSet::new());
        let mut are = Entries::WithoutEnd;
        for number in 1..=self.config.pages_per_list {
            let page = match self.page::<P>(path, query, number).await? {
                Said::Value { value, total } => {
                    counted = total.or(counted);
                    value.into_entries()
                }
                Said::NotThere => return Ok(Said::NotThere),
                Said::NotAllowed => return Ok(Said::NotAllowed),
            };
            let is_empty = page.is_empty();
            on_pages += page.len();
            entries.extend(page.into_iter().flatten());
            let added = &entries[keys.len()..];
            if !added
                .iter()
                .all(|entry: &P::Entry| keys.insert(entry.key()))
            {
                are = Entries::Moved;
                break;
            }
            if entries.len() >= most {
                entries.truncate(most);
                are = Entries::Enough;
                break;
            }
            if is_empty || counted.is_some_and(|counted| on_pages >= counted) {
                let is_whole = entries.len() >= counted.unwrap_or(on_pages);
                are = if is_whole {
                    Entries::All
                } else {
                    Entries::NotAll
                };
                break;
            }
        }
        Ok(Said::Value {
            value: Listed { entries, are },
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
            .header(AUTHORIZATION, self.signature.clone());
        // Held until the answer is read. Nothing closes the semaphore, which is all that could go wrong.
        let _place = self.places.acquire().await;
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

/// Follows a redirect below `api` alone. Any other address would be told what I ask, also another service on the same host,
/// and one without `https` everybody on the way too.
fn follow(api: &Url, attempt: Attempt<'_>) -> Action {
    let to = attempt.url();
    let below = to.path().strip_prefix(api.path());
    let stays = to.origin() == api.origin() && below.is_some_and(|rest| rest.starts_with('/'));
    if stays && attempt.previous().len() <= SENT_ON {
        attempt.follow()
    } else {
        attempt.error("not followed")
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
    let reason = if error.is_redirect() {
        "Forgejo sends on to another address: the one that is configured has to be the last one"
    } else if error.is_connect() {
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
