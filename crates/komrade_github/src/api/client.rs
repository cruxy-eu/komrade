//! GitHub's GraphQL API over one HTTP client, with the login of `gh`.

use std::collections::BTreeSet;
use std::process::{ExitStatus, Output};
use std::time::Duration;

use exn::{Exn, ResultExt};
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, RETRY_AFTER, USER_AGENT};
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::process::Command;
use tokio::sync::Mutex;

use super::answer::{GraphError, Response, Said};
use super::spent::Spent;
use super::{
    Answer, AskError, Cursor, FoundPullRequests, GitHubApi, GitHubMerges, HeadBranch, ItemText,
    Merge, MergeError, Mergeable, MergedBranch, NumberIn, Page, Pages, RepositoryName, TitlesPage,
    WholePullRequest, answer, content, items, merged, merging, text, titles,
};

/// How [`GitHubClient`] reaches GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubClientConfig {
    /// Where GitHub's API is.
    pub api_url: String,
    /// The host that `gh` is signed in to, and hands out the token of.
    pub host: String,
    /// How long one request may take.
    pub timeout: Duration,
    /// How long connecting to GitHub may take of that. A request that takes too long later may have reached it, and one
    /// that never got a connection did not.
    pub connect_timeout: Duration,
    /// How long `gh` may take to hand out its token.
    pub token_timeout: Duration,
    /// How long to wait when GitHub refuses for a rate limit and names no time.
    /// GitHub asks for a minute at least.
    pub wait_when_unsaid: Duration,
    /// How many titles one search brings: more than anybody reads below a field, so that some are left when others are
    /// listed already.
    pub titles_per_search: u32,
}

impl Default for GitHubClientConfig {
    fn default() -> Self {
        Self {
            api_url: "https://api.github.com".into(),
            host: "github.com".into(),
            timeout: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(10),
            token_timeout: Duration::from_secs(10),
            wait_when_unsaid: Duration::from_secs(60),
            titles_per_search: 20,
        }
    }
}

/// Why a [`GitHubClient`] was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the HTTP client for GitHub could not be set up")]
pub struct GitHubClientError;

/// GitHub's GraphQL API, with the login of `gh`.
///
/// It keeps one HTTP client.
/// It asks `gh` for its token when it first needs one, again after GitHub refused the one it holds, and where it counts
/// which account `gh` is switched to: as the lists are read from their start, and before a merge.
/// It starts no process and opens no connection until it is asked something.
/// The token stays in memory.
pub struct GitHubClient {
    config: GitHubClientConfig,
    http: reqwest::Client,
    /// What sends a merge, and nothing else: nothing in it sends again by itself.
    merges: reqwest::Client,
    /// The program that hands out the token.
    gh: &'static str,
    token: Mutex<Option<String>>,
    /// What GitHub said went wrong with a part of an answer, so that each message is logged once.
    logged: std::sync::Mutex<BTreeSet<LeftOut>>,
}

/// Something that GitHub left out of an answer.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct LeftOut {
    /// What it was left out of.
    of: &'static str,
    /// What GitHub said to it, without the ID of the request, which is another one each time.
    message: String,
}

impl LeftOut {
    fn new(of: &'static str, message: &str) -> Self {
        // As in `C0DE:1A2B:33FF:44AA:65F0A1B2`.
        let is_id = |word: &&str| {
            let word = word.trim_matches(|it: char| !it.is_ascii_alphanumeric());
            word.matches(':').count() > 1
                && word.chars().all(|it| it == ':' || it.is_ascii_hexdigit())
        };
        let words: Vec<&str> = message.split(' ').filter(|word| !is_id(word)).collect();
        Self {
            of,
            message: words.join(" "),
        }
    }
}

/// Why `gh` handed out no token. It never repeats what `gh` printed to standard output.
#[derive(Debug, thiserror::Error)]
enum NoToken {
    #[error("gh ended with {status}: {reason}")]
    Refused {
        status: ExitStatus,
        /// What it printed to standard error.
        reason: String,
    },
    #[error("gh printed no token")]
    Empty,
}

/// The token that `gh` printed.
fn token_in(printed: &Output) -> Result<String, NoToken> {
    if !printed.status.success() {
        return Err(NoToken::Refused {
            status: printed.status,
            reason: String::from_utf8_lossy(&printed.stderr).trim().to_owned(),
        });
    }
    match String::from_utf8_lossy(&printed.stdout).trim() {
        "" => Err(NoToken::Empty),
        token => Ok(token.to_owned()),
    }
}

/// Whose token a question is asked with.
#[derive(Clone, Copy)]
enum Login {
    /// The one that is held, or that of `gh` when none is.
    Held,
    /// The one that `gh` is switched to now.
    Now,
}

/// The query for the lists: a page of each list of open pull requests that concern the login, each pull request whole.
const QUERY: &str = include_str!("pull_requests.graphql");

/// What each list searches for. `@me` is the login of the token, and `user-review-requested` names no team.
const OPENED: &str = "is:pr is:open archived:false author:@me sort:updated-desc";
const ASKING_REVIEW: &str =
    "is:pr is:open archived:false user-review-requested:@me sort:updated-desc";

const RATE_LIMIT_REMAINING: &str = "x-ratelimit-remaining";
const RATE_LIMIT_RESET: &str = "x-ratelimit-reset";

/// GitHub refuses a request that does not say who sends it.
const AGENT: &str = concat!("komrade/", env!("CARGO_PKG_VERSION"));

/// Asks once more what got no answer over a connection, within the time that one request has.
///
/// A connection that was kept while the machine slept may be gone, and only a question that is written on it finds that
/// out. A question reads alone, so it does no harm twice.
fn once_more(api_url: &str) -> reqwest::retry::Builder {
    let url = reqwest::Url::parse(api_url).ok();
    let host = url.and_then(|it| it.host_str().map(str::to_owned));
    // An address without a host is never asked.
    reqwest::retry::for_host(host.unwrap_or_default())
        .max_retries_per_request(1)
        .classify_fn(|asked| {
            let error = asked.error();
            let of_reqwest = error.and_then(|it| it.downcast_ref::<reqwest::Error>());
            let has_no_connection = of_reqwest.is_some_and(reqwest::Error::is_connect);
            if error.is_some() && !has_no_connection {
                asked.retryable()
            } else {
                asked.success()
            }
        })
}

impl GitHubClient {
    /// # Errors
    ///
    /// [`GitHubClientError`] when the HTTP client cannot be set up, as when the system has no TLS.
    pub fn new(config: GitHubClientConfig) -> exn::Result<Self, GitHubClientError> {
        let client = || {
            reqwest::Client::builder()
                .timeout(config.timeout)
                .connect_timeout(config.connect_timeout)
        };
        let http = client().retry(once_more(&config.api_url)).build();
        let http = http.or_raise(|| GitHubClientError)?;
        let merges = client()
            .retry(reqwest::retry::never())
            // A request on a connection that was kept, and closed by the server meanwhile, is sent again below that.
            .pool_max_idle_per_host(0)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .or_raise(|| GitHubClientError)?;
        Ok(Self {
            config,
            http,
            merges,
            gh: "gh",
            token: Mutex::new(None),
            logged: std::sync::Mutex::default(),
        })
    }

    /// The token of `login`.
    ///
    /// The limit covers the wait for another question that asks `gh` already, so no question waits longer than it.
    async fn token(&self, login: Login) -> exn::Result<String, AskError> {
        tokio::time::timeout(self.config.token_timeout, self.token_of_gh(login))
            .await
            .unwrap_or_else(|_| {
                Err(Exn::new(AskError::Unreachable {
                    reason: "gh did not hand out its token in time".into(),
                }))
            })
    }

    async fn token_of_gh(&self, login: Login) -> exn::Result<String, AskError> {
        let mut held = self.token.lock().await;
        if let (Login::Held, Some(token)) = (login, held.as_ref()) {
            return Ok(token.clone());
        }
        // Without a word of `gh`, nothing more is asked as the account that it may have been switched away from.
        *held = None;
        let output = Command::new(self.gh)
            .args(["auth", "token", "--hostname", &self.config.host])
            // A `gh` that hangs ends with the question that gave up on it.
            .kill_on_drop(true)
            .output()
            .await
            .map_err(|error| {
                let says = match error.kind() {
                    std::io::ErrorKind::NotFound => AskError::Unreachable {
                        reason: "`gh` was not found on the `PATH` of the daemon".into(),
                    },
                    _ => AskError::NotSignedIn,
                };
                Exn::new(error).raise(says)
            })?;
        let token = token_in(&output).or_raise(|| AskError::NotSignedIn)?;
        *held = Some(token.clone());
        Ok(token)
    }
}

/// Whether the request that failed with `error` was never sent: there was no connection to send it over.
fn never_left(error: &reqwest::Error) -> bool {
    error.is_connect() || error.is_builder()
}

/// A request that got no answer, with the reason that is shown for it.
fn unanswered(error: reqwest::Error) -> Exn<AskError> {
    // Connecting that took too long is both.
    let reason = if error.is_connect() {
        "no connection to GitHub"
    } else if error.is_timeout() {
        "GitHub did not answer in time"
    } else {
        "the request to GitHub failed"
    };
    Exn::new(error).raise(AskError::Unreachable {
        reason: reason.into(),
    })
}

/// The whole of `answered`, once its body is here.
async fn arrived(answered: reqwest::Response) -> exn::Result<Response, AskError> {
    let header = |headers: &HeaderMap, name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    let headers = answered.headers();
    let mut response = Response {
        status: answered.status().as_u16(),
        retry_after: header(headers, RETRY_AFTER.as_str()),
        rate_limit_remaining: header(headers, RATE_LIMIT_REMAINING),
        rate_limit_reset: header(headers, RATE_LIMIT_RESET),
        body: Vec::new(),
    };
    response.body = answered.bytes().await.map_err(unanswered)?.to_vec();
    Ok(response)
}

impl GitHubClient {
    /// Sends GitHub `question`, and returns its answer as it arrived.
    async fn post(&self, question: &serde_json::Value) -> Answer<Response> {
        let token = match self.token(Login::Held).await {
            Ok(token) => token,
            Err(error) => return Answer::unasked(Err(error)),
        };
        let sent = self
            .http
            .post(format!("{}/graphql", self.config.api_url))
            .header(USER_AGENT, AGENT)
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .json(question)
            .send()
            .await;
        match sent {
            Ok(answered) => Answer {
                found: arrived(answered).await,
                spent: Spent::NotSaid,
            },
            Err(error) if never_left(&error) => Answer::unasked(Err(unanswered(error))),
            Err(error) => Answer {
                found: Err(unanswered(error)),
                spent: Spent::NotSaid,
            },
        }
    }

    /// Logs what GitHub said went wrong with a part `of` an answer. The same is said each time that part is asked for.
    fn log_once<'a>(&self, of: &'static str, errors: impl IntoIterator<Item = &'a GraphError>) {
        let mut logged = self
            .logged
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for GraphError { message, .. } in errors {
            if logged.insert(LeftOut::new(of, message)) {
                tracing::warn!(of, %message, "GitHub left out a part of its answer");
            }
        }
    }

    /// Sends GitHub `question`, and returns what its answer says.
    ///
    /// Lets go of the token when GitHub did not take it.
    async fn ask<T: DeserializeOwned>(&self, question: &serde_json::Value) -> Answer<Said<T>> {
        let Answer { found, spent } = self.post(question).await;
        let response = match found {
            Ok(response) => response,
            Err(error) => {
                return Answer {
                    found: Err(error),
                    spent,
                };
            }
        };
        let said = response.said(chrono::Utc::now(), self.config.wait_when_unsaid);
        if matches!(&said.found, Err(error) if **error == AskError::NotSignedIn) {
            *self.token.lock().await = None;
        }
        said
    }

    /// As [`ask`](Self::ask), as the account that `gh` is switched to now. What is asked and merged after it goes by the
    /// token that is held then, which another question may have asked `gh` for again.
    async fn ask_as_now<T: DeserializeOwned>(
        &self,
        question: &serde_json::Value,
    ) -> Answer<Said<T>> {
        match self.token(Login::Now).await {
            Ok(_) => self.ask(question).await,
            Err(error) => Answer::unasked(Err(error)),
        }
    }
}

impl GitHubMerges for GitHubClient {
    async fn mergeable(
        &self,
        number: u64,
        repository: &RepositoryName,
    ) -> Answer<Option<Mergeable>> {
        // GitHub refuses a question about a number that it can give to nothing.
        if i32::try_from(number).is_err() {
            return Answer::unasked(Ok(None));
        }
        let question = merging::question(number, repository);
        let said = self.ask_as_now(&question).await;
        said.and_then(|said| merging::found(said.data, &said.errors).map_err(Exn::new))
    }

    async fn merge(&self, merge: &Merge) -> Result<(), MergeError> {
        let token = self
            .token(Login::Held)
            .await
            .map_err(|error| not_asked(&error))?;
        let (path, body) = merging::request(merge);
        let sent = self
            .merges
            .put(format!("{}{path}", self.config.api_url))
            .header(USER_AGENT, AGENT)
            .header(ACCEPT, "application/vnd.github+json")
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .json(&body)
            .send()
            .await;
        let answered = match sent {
            Ok(answered) => arrived(answered).await,
            Err(error) if never_left(&error) => return Err(not_asked(&unanswered(error))),
            Err(error) => Err(unanswered(error)),
        };
        let response = answered.map_err(|error| MergeError::NotKnown {
            reason: match &*error {
                AskError::Unreachable { reason } => reason.clone(),
                error @ (AskError::NotSignedIn | AskError::AskedToWait { .. }) => error.to_string(),
            },
        })?;
        let merged = response.merged(chrono::Utc::now(), self.config.wait_when_unsaid);
        let not_signed_in = MergeError::NotAsked {
            error: AskError::NotSignedIn,
        };
        if merged == Err(not_signed_in) {
            *self.token.lock().await = None;
        }
        merged
    }
}

/// GitHub got no merge, because of `error`.
fn not_asked(error: &Exn<AskError>) -> MergeError {
    MergeError::NotAsked {
        error: (**error).clone(),
    }
}

impl GitHubApi for GitHubClient {
    async fn pull_requests(&self, pages: &Pages) -> Answer<FoundPullRequests> {
        let (opened, asking) = (pages.opened.as_ref(), pages.asking_review.as_ref());
        fn cursor(page: Option<&Page>) -> Option<&str> {
            page?.after.as_ref().map(Cursor::as_str)
        }
        let question = json!({
            "query": QUERY,
            "variables": {
                "opened": OPENED,
                "asking": ASKING_REVIEW,
                "withOpened": opened.is_some(),
                "withAsking": asking.is_some(),
                "firstOpened": opened.map(|page| page.first),
                "firstAsking": asking.map(|page| page.first),
                "afterOpened": cursor(opened),
                "afterAsking": cursor(asking),
            },
        });
        let is_from_the_start = |page: &Page| page.after.is_none();
        let said = if opened.into_iter().chain(asking).any(is_from_the_start) {
            self.ask_as_now(&question).await
        } else {
            self.ask(&question).await
        };
        said.and_then(|said| {
            // A pull request that is left out has no name, so it reads as one that is closed.
            for error in &said.errors {
                self.log_once(error.list(), [error]);
            }
            answer::found(said, pages)
        })
    }

    async fn merged_from(&self, branches: &[HeadBranch]) -> Answer<Vec<MergedBranch>> {
        if branches.is_empty() {
            return Answer::unasked(Ok(Vec::new()));
        }
        let said = self.ask(&merged::question(branches)).await;
        said.and_then(|said| {
            self.log_once("what was merged", &said.errors);
            Ok(merged::merged(branches, said.data))
        })
    }

    async fn items(&self, number: u64, repositories: &[RepositoryName]) -> Answer<Vec<NumberIn>> {
        // GitHub refuses a question about a number that it can give to nothing.
        if repositories.is_empty() || i32::try_from(number).is_err() {
            let nothing = |repository: &RepositoryName| NumberIn::Nothing {
                repository: repository.clone(),
            };
            return Answer::unasked(Ok(repositories.iter().map(nothing).collect()));
        }
        let said = self.ask(&items::question(number, repositories)).await;
        said.and_then(|said| {
            // It also says so of a number that nothing has.
            tracing::debug!(number, errors = ?said.errors, "GitHub looked up a number");
            Ok(items::found(repositories, said.data))
        })
    }

    async fn titles(
        &self,
        words: &[String],
        repositories: &[RepositoryName],
    ) -> Answer<TitlesPage> {
        let Some(question) = titles::question(words, repositories, self.config.titles_per_search)
        else {
            return Answer::unasked(Ok(titles::not_searched()));
        };
        let said = self.ask(&question).await;
        said.and_then(|said| {
            tracing::debug!(errors = ?said.errors, "GitHub searched titles");
            Ok(titles::found(repositories, said.data))
        })
    }

    async fn item_text(
        &self,
        number: u64,
        repository: &RepositoryName,
    ) -> Answer<Option<ItemText>> {
        // GitHub refuses a question about a number that it can give to nothing.
        if i32::try_from(number).is_err() {
            return Answer::unasked(Ok(None));
        }
        let said = self.ask(&text::question(number, repository)).await;
        said.and_then(|said| text::found(said.data, &said.errors).map_err(Exn::new))
    }

    async fn whole_pull_request(
        &self,
        number: u64,
        repository: &RepositoryName,
    ) -> Answer<Option<WholePullRequest>> {
        // GitHub refuses a question about a number that it can give to nothing.
        if i32::try_from(number).is_err() {
            return Answer::unasked(Ok(None));
        }
        let said = self.ask(&content::question(number, repository)).await;
        said.and_then(|said| content::found(said.data, &said.errors).map_err(Exn::new))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex as Shared};

    use axum::extract::State;
    use axum::routing::{post, put};
    use axum::{Json, Router};
    use chrono::TimeZone;
    use serde_json::Value;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpSocket};

    use super::super::spent::RATE_LIMIT;
    use super::super::{Budget, FullCommitId, MergeMethod};
    use super::*;

    /// GitHub that finds nothing, whatever it is asked, says `cost` where it is asked for that and `errors` next to it,
    /// and holds the queries it was sent.
    #[derive(Clone)]
    struct GitHub {
        cost: Option<Value>,
        errors: Value,
        asked: Arc<Shared<Vec<String>>>,
    }

    impl GitHub {
        /// Serves it, and returns a client of it.
        async fn serve(cost: Option<Value>, errors: Value) -> (GitHubClient, Self) {
            let github = Self {
                cost,
                errors,
                asked: Arc::default(),
            };
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
            let address = listener.local_addr().expect("it is bound");
            let router = Router::new()
                .route("/graphql", post(Self::answer))
                .with_state(github.clone());
            tokio::spawn(async move { axum::serve(listener, router).await });
            (client_of(address).await, github)
        }

        async fn answer(State(github): State<Self>, Json(question): Json<Value>) -> Json<Value> {
            let query = question["query"].as_str().expect("a query").to_owned();
            let empty = json!({ "pageInfo": { "hasNextPage": false }, "nodes": [] });
            let mut data = if query.contains("opened: search(") {
                json!({ "opened": empty })
            } else if query.contains("search(") {
                json!({ "search": empty })
            } else {
                json!({})
            };
            if let Some(cost) = github.cost {
                data["rateLimit"] = cost;
            }
            github.asked.lock().expect("nothing panicked").push(query);
            Json(json!({ "data": data, "errors": github.errors }))
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().expect("nothing panicked").clone()
        }
    }

    fn widgets() -> RepositoryName {
        RepositoryName {
            owner: "acme".into(),
            name: "widgets".into(),
        }
    }

    /// What GitHub says of a question that cost one point.
    fn one_point() -> Value {
        json!({ "cost": 1, "limit": 5000, "remaining": 4943, "resetAt": "2026-12-28T14:51:53Z" })
    }

    /// What [`one_point`] is read as.
    fn said_as_one_point() -> Spent {
        let resets_at = chrono::Utc
            .with_ymd_and_hms(2026, 12, 28, 14, 51, 53)
            .unwrap();
        let left = Budget {
            limit: 5000,
            remaining: 4943,
            resets_at,
        };
        Spent::Points { cost: 1, left }
    }

    /// What `answer` took, which says something that is of use.
    fn spent_on<T>(answer: Answer<T>) -> Spent {
        answer.found.map(|_| answer.spent).expect("an answer")
    }

    /// What the six questions of the port took, each asked once.
    async fn spent_on_each_question(client: &GitHubClient) -> [Spent; 6] {
        let pages = Pages {
            opened: Some(Page {
                first: 1,
                after: None,
            }),
            asking_review: None,
        };
        let branch = HeadBranch {
            repository: widgets(),
            branch: "feature/login".into(),
        };
        [
            spent_on(client.pull_requests(&pages).await),
            spent_on(client.merged_from(&[branch]).await),
            spent_on(client.items(4, &[widgets()]).await),
            spent_on(client.titles(&["login".into()], &[widgets()]).await),
            spent_on(client.item_text(4, &widgets()).await),
            spent_on(client.whole_pull_request(4, &widgets()).await),
        ]
    }

    #[tokio::test]
    async fn each_question_asks_what_it_costs_and_its_answer_says_it() {
        let (client, github) = GitHub::serve(Some(one_point()), json!([])).await;

        let spent = spent_on_each_question(&client).await;

        assert_eq!(spent, [said_as_one_point(); 6]);
        let asked = github.asked();
        assert_eq!(asked.len(), 6, "one request for each question");
        for query in asked {
            assert_eq!(query.matches(RATE_LIMIT).count(), 1, "{query}");
        }
    }

    const HEAD: &str = "1111111111111111111111111111111111111111";

    /// What GitHub says of a pull request that can be merged, with `changes` in it.
    fn mergeable(changes: &Value) -> Value {
        let mut pull_request = json!({
            "state": "OPEN",
            "isDraft": false,
            "headRefOid": HEAD,
            "baseRefName": "main",
            "mergeable": "MERGEABLE",
            "mergeStateStatus": "CLEAN",
            "isMergeQueueEnabled": false,
            "reviewDecision": null,
            "latestOpinionatedReviews": { "pageInfo": { "hasNextPage": false }, "nodes": [] },
            "statusCheckRollup": null,
        });
        for (name, value) in changes.as_object().expect("an object") {
            pull_request[name] = value.clone();
        }
        json!({ "data": { "repository": {
            "nameWithOwner": "acme/widgets",
            "viewerPermission": "ADMIN",
            "viewerDefaultMergeMethod": "SQUASH",
            "pullRequest": pull_request,
        } } })
    }

    /// How a GitHub of a test takes a merge.
    #[derive(Clone, Copy, Debug)]
    enum Takes {
        Answers(u16),
        /// It stops the clock of the test, which then runs to the limit of the client by itself. So this comes last.
        NeverAnswers,
        /// It sends whoever merges to another address of its own.
        SendsOn,
    }

    /// Serves a GitHub that says `question` of its pull request and takes a merge so, and holds the merges that came.
    async fn that_merges(question: Value, takes: Takes) -> (GitHubClient, Arc<Shared<Vec<Value>>>) {
        let sent: Arc<Shared<Vec<Value>>> = Arc::default();
        let seen = Arc::clone(&sent);
        let take = move |Json(body): Json<Value>| async move {
            seen.lock().expect("nothing panicked").push(body);
            let status = match takes {
                Takes::Answers(status) => status,
                Takes::NeverAnswers => {
                    tokio::time::pause();
                    return std::future::pending().await;
                }
                Takes::SendsOn => 307,
            };
            let status = axum::http::StatusCode::from_u16(status).expect("a status");
            let to = [(axum::http::header::LOCATION, "/moved")];
            (
                status,
                to,
                Json(json!({ "merged": true, "message": "Said" })),
            )
        };
        let router = Router::new()
            .route("/graphql", post(move || async move { Json(question) }))
            .route("/repos/acme/widgets/pulls/4/merge", put(take.clone()))
            .route("/moved", put(take));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = listener.local_addr().expect("it is bound");
        tokio::spawn(async move { axum::serve(listener, router).await });
        let client = GitHubClient::new(GitHubClientConfig {
            api_url: format!("http://{address}"),
            ..GitHubClientConfig::default()
        })
        .expect("a client");
        *client.token.lock().await = Some("a token".into());
        (client, sent)
    }

    fn merge() -> Merge {
        Merge {
            repository: widgets(),
            number: 4,
            head: FullCommitId::new(HEAD).expect("a whole name"),
            method: MergeMethod::Squash,
        }
    }

    #[tokio::test]
    async fn a_merge_is_sent_once_whatever_comes_of_it() {
        let not_known = |reason: &str| {
            Err(MergeError::NotKnown {
                reason: reason.into(),
            })
        };
        let moved = MergeError::Refused {
            reason: "the repository moved".into(),
        };
        for (takes, expected) in [
            (Takes::Answers(200), Ok(())),
            (Takes::Answers(409), Err(MergeError::AnotherHead)),
            (Takes::Answers(502), not_known("GitHub answered 502")),
            (Takes::SendsOn, Err(moved)),
            (
                Takes::NeverAnswers,
                not_known("GitHub did not answer in time"),
            ),
        ] {
            let (client, sent) = that_merges(mergeable(&json!({})), takes).await;
            assert_eq!(client.merge(&merge()).await, expected, "{takes:?}");
            let body = json!({ "sha": HEAD, "merge_method": "squash" });
            assert_eq!(*sent.lock().expect("nothing panicked"), [body], "{takes:?}");
        }
    }

    #[tokio::test]
    async fn a_merge_is_sent_on_a_connection_of_its_own_and_not_again_when_that_closes() {
        // It answers the question, takes the merge, and closes the connection in place of an answer.
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = listener.local_addr().expect("it is bound");
        let merges = Arc::new(Shared::new(0));
        let seen = Arc::clone(&merges);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = vec![0; 8192];
                let read = stream.read(&mut request).await.unwrap_or_default();
                if request[..read].starts_with(b"PUT") {
                    *seen.lock().expect("nothing panicked") += 1;
                    continue;
                }
                let body = mergeable(&json!({})).to_string();
                let length = body.len();
                let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {length}\r\n\r\n");
                let _ = stream.write_all((head + &body).as_bytes()).await;
            }
        });
        let client = GitHubClient::new(GitHubClientConfig {
            api_url: format!("http://{address}"),
            ..GitHubClientConfig::default()
        })
        .expect("a client");
        *client.token.lock().await = Some("a token".into());

        let merged = client.merge(&merge()).await;

        let is_not_known = matches!(merged, Err(MergeError::NotKnown { .. }));
        assert!(is_not_known, "{merged:?}");
        assert_eq!(*merges.lock().expect("nothing panicked"), 1);
    }

    /// Answers the one request that is read from `stream`, and says whether that was a merge.
    async fn take_one(stream: &mut tokio::net::TcpStream) -> Option<bool> {
        let mut request = vec![0; 8192];
        let read = stream.read(&mut request).await.ok()?;
        let is_merge = match read {
            0 => return None,
            read => request[..read].starts_with(b"PUT"),
        };
        let body = match is_merge {
            true => json!({ "merged": true }).to_string(),
            false => mergeable(&json!({})).to_string(),
        };
        let length = body.len();
        let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {length}\r\n\r\n");
        stream.write_all((head + &body).as_bytes()).await.ok()?;
        Some(is_merge)
    }

    /// A client of the GitHub at `address`. It holds a token, and its `gh` is `echo`, so that no real one is started.
    async fn client_of(address: std::net::SocketAddr) -> GitHubClient {
        let mut client = GitHubClient::new(GitHubClientConfig {
            api_url: format!("http://{address}"),
            ..GitHubClientConfig::default()
        })
        .expect("a client");
        client.gh = "echo";
        *client.token.lock().await = Some("a token".into());
        client
    }

    #[tokio::test]
    async fn no_merge_goes_over_a_connection_that_was_used_before() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = listener.local_addr().expect("it is bound");
        // What each connection that carried a merge had carried when it came.
        let before = Arc::new(Shared::new(Vec::new()));
        let seen = Arc::clone(&before);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let seen = Arc::clone(&seen);
                tokio::spawn(async move {
                    let mut carried = 0;
                    while let Some(is_merge) = take_one(&mut stream).await {
                        if is_merge {
                            seen.lock().expect("nothing panicked").push(carried);
                        }
                        carried += 1;
                    }
                });
            }
        });
        let client = client_of(address).await;

        for _ in 0..3 {
            let asked = client.mergeable(4, &widgets()).await;
            assert!(asked.found.is_ok(), "it answers");
            assert_eq!(client.merge(&merge()).await, Ok(()));
        }

        assert_eq!(*before.lock().expect("nothing panicked"), [0, 0, 0]);
    }

    /// GitHub that lets go of the connections it holds without a word, as when the machine slept: whoever writes on one
    /// is told then that it is gone. It answers one question on each of `answers` connections, and on no other. Returns
    /// how many questions came.
    async fn that_lets_go(answers: usize) -> (GitHubClient, Arc<Shared<usize>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = listener.local_addr().expect("it is bound");
        let came = Arc::new(Shared::new(0));
        let seen = Arc::clone(&came);
        tokio::spawn(async move {
            let mut left = answers;
            while let Ok((mut stream, _)) = listener.accept().await {
                if left > 0 {
                    left -= 1;
                    *seen.lock().expect("nothing panicked") += 1;
                    take_one(&mut stream).await;
                }
                // What is not read as it is closed resets the connection.
                if stream.readable().await.is_ok() {
                    *seen.lock().expect("nothing panicked") += 1;
                }
            }
        });
        (client_of(address).await, came)
    }

    #[tokio::test]
    async fn a_question_on_a_connection_that_is_gone_is_asked_once_more() {
        let (client, came) = that_lets_go(2).await;
        for nth in ["the first", "the one after a sleep"] {
            let asked = client.mergeable(4, &widgets()).await;
            assert!(asked.found.is_ok(), "{nth}: {:?}", asked.found);
        }
        assert_eq!(*came.lock().expect("nothing panicked"), 3);
    }

    #[tokio::test]
    async fn a_question_that_fails_twice_is_not_asked_again() {
        let (client, came) = that_lets_go(0).await;
        let asked = client.mergeable(4, &widgets()).await;
        let reason = "the request to GitHub failed".to_owned();
        let error = asked.found.unwrap_err();
        assert_eq!(*error, AskError::Unreachable { reason });
        assert_eq!(asked.spent, Spent::NotSaid);
        assert_eq!(*came.lock().expect("nothing panicked"), 2);
    }

    #[tokio::test]
    async fn a_merge_that_reaches_nobody_was_not_asked_for() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = listener.local_addr().expect("it is bound");
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("the question comes");
            // Nobody listens any more once the question is answered.
            drop(listener);
            take_one(&mut stream).await;
        });
        let client = client_of(address).await;
        let asked = client.mergeable(4, &widgets()).await;
        assert!(asked.found.is_ok(), "it answers");

        let merged = client.merge(&merge()).await;

        assert!(
            matches!(merged, Err(MergeError::NotAsked { .. })),
            "{merged:?}"
        );
    }

    #[tokio::test]
    async fn a_token_that_is_refused_is_let_go() {
        let (client, _) = that_merges(mergeable(&json!({})), Takes::Answers(401)).await;

        let not_signed_in = MergeError::NotAsked {
            error: AskError::NotSignedIn,
        };
        assert_eq!(client.merge(&merge()).await, Err(not_signed_in));
        assert_eq!(*client.token.lock().await, None);
    }

    /// What the `gh` of a test, which is `echo`, hands out as its token.
    const TOKEN_NOW: &str = "Bearer auth token --hostname github.com";

    /// Serves a GitHub that answers each question with `answer` and takes each merge, and holds with which token each
    /// came. The client holds the token of the account that `gh` was switched away from.
    async fn after_a_switch(answer: Value) -> (GitHubClient, Arc<Shared<Vec<String>>>) {
        let came: Arc<Shared<Vec<String>>> = Arc::default();
        let see = |headers: &HeaderMap, came: &Shared<Vec<String>>| {
            let token = headers[AUTHORIZATION].to_str().expect("a text").to_owned();
            came.lock().expect("nothing panicked").push(token);
        };
        let (asked, merged) = (Arc::clone(&came), Arc::clone(&came));
        let router = Router::new()
            .route(
                "/graphql",
                post(move |headers: HeaderMap| async move {
                    see(&headers, &asked);
                    Json(answer)
                }),
            )
            .route(
                "/repos/acme/widgets/pulls/4/merge",
                put(move |headers: HeaderMap| async move {
                    see(&headers, &merged);
                    Json(json!({ "merged": true }))
                }),
            );
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = listener.local_addr().expect("it is bound");
        tokio::spawn(async move { axum::serve(listener, router).await });
        (client_of(address).await, came)
    }

    #[tokio::test]
    async fn a_merge_goes_out_as_the_account_that_gh_is_switched_to() {
        let (client, came) = after_a_switch(mergeable(&json!({}))).await;

        let asked = client.mergeable(4, &widgets()).await;
        let merged = client.merge(&merge()).await;

        assert!(asked.found.is_ok(), "it answers");
        assert_eq!(merged, Ok(()));
        assert_eq!(
            *came.lock().expect("nothing panicked"),
            [TOKEN_NOW, TOKEN_NOW]
        );
    }

    /// The page of what the login opened that starts `after` a cursor, or at the start of the list.
    fn page_of_opened(after: Option<&str>) -> Pages {
        Pages {
            opened: Some(Page {
                first: 1,
                after: after.map(Cursor::new),
            }),
            asking_review: None,
        }
    }

    #[tokio::test]
    async fn the_lists_are_read_from_their_start_as_the_account_that_gh_is_switched_to() {
        let empty = json!({ "pageInfo": { "hasNextPage": false }, "nodes": [] });
        let (mut client, came) = after_a_switch(json!({ "data": { "opened": empty } })).await;

        for after in [None, Some("a page")] {
            let answer = client.pull_requests(&page_of_opened(after)).await;
            assert!(answer.found.is_ok(), "it answers");
        }
        // A page after the first goes by the token that is held.
        client.gh = "false";
        let next = client.pull_requests(&page_of_opened(Some("a page"))).await;

        assert!(next.found.is_ok(), "gh is not asked for it");
        assert_eq!(*came.lock().expect("nothing panicked"), [TOKEN_NOW; 3]);
    }

    #[tokio::test]
    async fn a_pull_request_that_is_left_out_of_a_list_is_logged() {
        let sign_on = "Resource protected by organization SAML enforcement.";
        let (client, _) = after_a_switch(json!({
            "data": { "opened": { "pageInfo": { "hasNextPage": false }, "nodes": [null] } },
            "errors": [{
                "type": "FORBIDDEN",
                "path": ["opened", "nodes", 0],
                "message": sign_on,
            }],
        }))
        .await;

        let answer = client.pull_requests(&page_of_opened(None)).await;

        let opened = answer.found.expect("an answer").opened.expect("a list");
        assert!(opened.pull_requests.is_empty(), "it has no name");
        let logged = client.logged.lock().expect("nothing panicked");
        let of = "the pull requests that I opened";
        assert_eq!(*logged, BTreeSet::from([LeftOut::new(of, sign_on)]));
    }

    #[tokio::test]
    async fn what_is_left_out_is_logged_once_whatever_id_its_request_has() {
        let (client, _) = GitHub::serve(None, json!([])).await;
        let error = |id: &str| {
            let message =
                format!("Something went wrong. Please include `{id}` when reporting this.");
            serde_json::from_value::<GraphError>(json!({ "message": message })).expect("an error")
        };

        client.log_once("a list", &[error("C0DE:1A2B:33FF:44AA:65F0A1B2")]);
        client.log_once("a list", &[error("C0DE:5E6F:7788:99BB:65F0A1C3")]);

        assert_eq!(client.logged.lock().expect("nothing panicked").len(), 1);
    }

    #[test]
    fn why_gh_hands_out_no_token_is_said_without_what_it_printed_as_one() {
        use std::os::unix::process::ExitStatusExt;

        let printed = |code: i32| Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: b"gho_secret\n".to_vec(),
            stderr: b"no oauth token found for github.com\n".to_vec(),
        };

        assert_eq!(token_in(&printed(0)).expect("a token"), "gho_secret");
        let refused = token_in(&printed(1)).expect_err("it failed");
        assert_eq!(
            refused.to_string(),
            "gh ended with exit status: 1: no oauth token found for github.com"
        );
        assert!(!format!("{refused:?}").contains("gho_secret"));
    }

    #[tokio::test]
    async fn an_answer_that_does_not_say_what_it_cost_is_an_answer() {
        let (client, github) = GitHub::serve(None, json!([])).await;

        assert_eq!(spent_on_each_question(&client).await, [Spent::NotSaid; 6]);
        assert_eq!(github.asked().len(), 6);
    }

    #[tokio::test]
    async fn a_question_about_nothing_is_not_asked_and_took_nothing() {
        const TOO_LARGE: u64 = 1 << 40;
        let (client, github) = GitHub::serve(None, json!([])).await;
        let no_word = ["---".to_owned()];

        let spent = [
            spent_on(client.merged_from(&[]).await),
            spent_on(client.items(4, &[]).await),
            spent_on(client.items(TOO_LARGE, &[widgets()]).await),
            spent_on(client.titles(&no_word, &[widgets()]).await),
            spent_on(client.item_text(TOO_LARGE, &widgets()).await),
            spent_on(client.whole_pull_request(TOO_LARGE, &widgets()).await),
        ];

        assert_eq!(spent, [Spent::Nothing; 6]);
        assert_eq!(github.asked(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_question_that_never_left_took_nothing() {
        let (mut client, github) = GitHub::serve(Some(one_point()), json!([])).await;
        *client.token.lock().await = None;

        let missing = AskError::Unreachable {
            reason: "`gh` was not found on the `PATH` of the daemon".into(),
        };
        for (gh, says, why) in [
            ("/nowhere/gh", missing, "No such file"),
            ("false", AskError::NotSignedIn, "exit status: 1"),
        ] {
            client.gh = gh;
            let answer = client.items(4, &[widgets()]).await;
            assert_eq!(answer.spent, Spent::Nothing, "{says}");
            let error = answer.found.unwrap_err();
            assert_eq!(*error, says);
            // What asks logs the error whole.
            let whole = format!("{error:?}");
            assert!(whole.contains(why), "{whole}");
        }

        client.config.token_timeout = Duration::from_millis(1);
        let gh_hangs = client.token.lock().await;
        let answer = client.items(4, &[widgets()]).await;
        drop(gh_hangs);
        assert_eq!(answer.spent, Spent::Nothing);
        answer.found.unwrap_err();
        assert_eq!(github.asked(), Vec::<String>::new());

        // The port stays taken, so no other test listens there.
        let nobody_listens = TcpSocket::new_v4().expect("a socket");
        let any_port = "127.0.0.1:0".parse().expect("an address");
        nobody_listens.bind(any_port).expect("a free port");
        let address = nobody_listens.local_addr().expect("it is bound");
        client.config.api_url = format!("http://{address}");
        *client.token.lock().await = Some("a token".into());
        let answer = client.items(4, &[widgets()]).await;
        assert_eq!(answer.spent, Spent::Nothing, "there is no connection");
        answer.found.unwrap_err();
    }

    #[tokio::test]
    async fn a_question_for_which_connecting_hangs_never_left() {
        // The system takes the connection, and nobody answers what would make it a secure one.
        let silent = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = silent.local_addr().expect("it is bound");
        let client = GitHubClient::new(GitHubClientConfig {
            api_url: format!("https://{address}"),
            connect_timeout: Duration::from_millis(10),
            ..GitHubClientConfig::default()
        })
        .expect("a client");
        *client.token.lock().await = Some("a token".into());

        let answer = client.items(4, &[widgets()]).await;

        assert_eq!(answer.spent, Spent::Nothing);
        assert_eq!(
            *answer.found.unwrap_err(),
            AskError::Unreachable {
                reason: "no connection to GitHub".into()
            }
        );
    }

    #[tokio::test]
    async fn a_question_that_github_refuses_next_to_its_data_says_what_it_cost() {
        let sign_on = json!([{
            "type": "FORBIDDEN",
            "path": ["repository"],
            "message": "Resource protected by organization SAML enforcement.",
        }]);
        let (client, _) = GitHub::serve(Some(one_point()), sign_on).await;

        let answer = client.item_text(4, &widgets()).await;

        assert_eq!(answer.spent, said_as_one_point());
        answer.found.unwrap_err();
    }

    #[tokio::test]
    async fn an_error_about_the_cost_alone_changes_no_answer() {
        let no_cost = json!([{
            "type": "INTERNAL",
            "path": ["rateLimit"],
            "message": "Something went wrong",
        }]);
        let (client, _) = GitHub::serve(Some(Value::Null), no_cost).await;

        let answer = client.item_text(4, &widgets()).await;

        assert_eq!(answer.found.expect("an answer"), None, "nothing has it");
        assert_eq!(answer.spent, Spent::NotSaid);
    }
}
