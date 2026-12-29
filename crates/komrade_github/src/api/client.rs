//! GitHub's GraphQL API over one HTTP client, with the login of `gh`.

use std::collections::BTreeSet;
use std::time::Duration;

use exn::{Exn, ResultExt};
use reqwest::header::{AUTHORIZATION, HeaderMap, RETRY_AFTER, USER_AGENT};
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::process::Command;
use tokio::sync::Mutex;

use super::answer::{GraphError, Response, Said};
use super::{
    Answer, AskError, Cursor, FoundPullRequests, GitHubApi, HeadBranch, ItemText, MergedBranch,
    NumberIn, Page, Pages, RepositoryName, TitlesPage, items, merged, text, titles,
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
/// It asks `gh` for its token when it first needs one, and again after GitHub refused the one it holds:
/// it starts no process and opens no connection until it is asked something.
/// The token stays in memory.
pub struct GitHubClient {
    config: GitHubClientConfig,
    http: reqwest::Client,
    token: Mutex<Option<String>>,
    /// What GitHub said went wrong with a part of an answer, so that each message is logged once.
    logged: std::sync::Mutex<BTreeSet<String>>,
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

impl GitHubClient {
    /// # Errors
    ///
    /// [`GitHubClientError`] when the HTTP client cannot be set up, as when the system has no TLS.
    pub fn new(config: GitHubClientConfig) -> exn::Result<Self, GitHubClientError> {
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .or_raise(|| GitHubClientError)?;
        Ok(Self {
            config,
            http,
            token: Mutex::new(None),
            logged: std::sync::Mutex::default(),
        })
    }

    /// The token of `gh`, which is asked for it when none is held.
    ///
    /// The limit covers the wait for another question that asks `gh` already, so no question waits longer than it.
    async fn token(&self) -> exn::Result<String, AskError> {
        tokio::time::timeout(self.config.token_timeout, self.token_of_gh())
            .await
            .unwrap_or_else(|_| {
                Err(Exn::new(AskError::Unreachable {
                    reason: "gh did not hand out its token in time".into(),
                }))
            })
    }

    async fn token_of_gh(&self) -> exn::Result<String, AskError> {
        let mut held = self.token.lock().await;
        if let Some(token) = held.as_ref() {
            return Ok(token.clone());
        }
        let output = Command::new("gh")
            .args(["auth", "token", "--hostname", &self.config.host])
            // A `gh` that hangs ends with the question that gave up on it.
            .kill_on_drop(true)
            .output()
            .await
            .or_raise(|| AskError::NotSignedIn)?;
        let token = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !output.status.success() || token.is_empty() {
            return Err(Exn::new(AskError::NotSignedIn));
        }
        *held = Some(token.clone());
        Ok(token)
    }
}

/// A request that got no answer, with the reason that is shown for it.
fn unanswered(error: reqwest::Error) -> Exn<AskError> {
    let reason = if error.is_timeout() {
        "GitHub did not answer in time"
    } else if error.is_connect() {
        "no connection to GitHub"
    } else {
        "the request to GitHub failed"
    };
    Exn::new(error).raise(AskError::Unreachable {
        reason: reason.into(),
    })
}

impl GitHubClient {
    /// Sends GitHub `question`, and returns its answer as it arrived.
    async fn post(&self, question: &serde_json::Value) -> exn::Result<Response, AskError> {
        let token = self.token().await?;
        let answered = self
            .http
            .post(format!("{}/graphql", self.config.api_url))
            .header(USER_AGENT, AGENT)
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .json(question)
            .send()
            .await
            .map_err(unanswered)?;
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

    /// Logs what GitHub said went wrong with a part of an answer. The same is said each time that part is asked for.
    fn log_once(&self, errors: Vec<GraphError>) {
        let mut logged = self
            .logged
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for GraphError { message, .. } in errors {
            if !logged.contains(&message) {
                tracing::warn!(%message, "GitHub left out a part of its answer");
                logged.insert(message);
            }
        }
    }

    /// Sends GitHub `question`, and returns what its answer says.
    async fn ask<T: DeserializeOwned>(
        &self,
        question: &serde_json::Value,
    ) -> exn::Result<Said<T>, AskError> {
        let response = self.post(question).await?;
        self.checked(response.said(chrono::Utc::now(), self.config.wait_when_unsaid))
            .await
    }

    /// `read` as it is, after letting go of the token when GitHub did not take it.
    async fn checked<T>(&self, read: exn::Result<T, AskError>) -> exn::Result<T, AskError> {
        if matches!(&read, Err(error) if **error == AskError::NotSignedIn) {
            *self.token.lock().await = None;
        }
        read
    }
}

impl GitHubApi for GitHubClient {
    async fn pull_requests(
        &self,
        pages: &Pages,
    ) -> exn::Result<Answer<FoundPullRequests>, AskError> {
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
        let response = self.post(&question).await?;
        self.checked(response.read(pages, chrono::Utc::now(), self.config.wait_when_unsaid))
            .await
    }

    async fn merged_from(
        &self,
        branches: &[HeadBranch],
    ) -> exn::Result<Answer<Vec<MergedBranch>>, AskError> {
        if branches.is_empty() {
            return Ok(Answer::unasked(Vec::new()));
        }
        let said = self.ask(&merged::question(branches)).await?;
        self.log_once(said.errors);
        Ok(Answer {
            found: merged::merged(branches, said.data),
            spent: said.spent,
        })
    }

    async fn items(
        &self,
        number: u64,
        repositories: &[RepositoryName],
    ) -> exn::Result<Answer<Vec<NumberIn>>, AskError> {
        // GitHub refuses a question about a number that it can give to nothing.
        if repositories.is_empty() || i32::try_from(number).is_err() {
            let nothing = |repository: &RepositoryName| NumberIn::Nothing {
                repository: repository.clone(),
            };
            return Ok(Answer::unasked(repositories.iter().map(nothing).collect()));
        }
        let said = self.ask(&items::question(number, repositories)).await?;
        // It also says so of a number that nothing has.
        tracing::debug!(number, errors = ?said.errors, "GitHub looked up a number");
        Ok(Answer {
            found: items::found(repositories, said.data),
            spent: said.spent,
        })
    }

    async fn titles(
        &self,
        words: &[String],
        repositories: &[RepositoryName],
    ) -> exn::Result<Answer<TitlesPage>, AskError> {
        let Some(question) = titles::question(words, repositories, self.config.titles_per_search)
        else {
            return Ok(Answer::unasked(titles::not_searched()));
        };
        let said = self.ask(&question).await?;
        tracing::debug!(errors = ?said.errors, "GitHub searched titles");
        Ok(Answer {
            found: titles::found(repositories, said.data),
            spent: said.spent,
        })
    }

    async fn item_text(
        &self,
        number: u64,
        repository: &RepositoryName,
    ) -> exn::Result<Answer<Option<ItemText>>, AskError> {
        // GitHub refuses a question about a number that it can give to nothing.
        if i32::try_from(number).is_err() {
            return Ok(Answer::unasked(None));
        }
        let said = self.ask(&text::question(number, repository)).await?;
        Ok(Answer {
            found: text::found(said.data, &said.errors).map_err(Exn::new)?,
            spent: said.spent,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex as Shared};

    use axum::extract::State;
    use axum::routing::post;
    use axum::{Json, Router};
    use chrono::TimeZone;
    use serde_json::Value;
    use tokio::net::TcpListener;

    use super::super::spent::RATE_LIMIT;
    use super::super::{Budget, Spent};
    use super::*;

    /// GitHub that finds nothing, whatever it is asked, says `cost` where it is asked for that, and holds the queries
    /// it was sent.
    #[derive(Clone)]
    struct GitHub {
        cost: Option<Value>,
        asked: Arc<Shared<Vec<String>>>,
    }

    impl GitHub {
        /// Serves it, and returns a client of it that has a token, so that no `gh` is started.
        async fn serve(cost: Option<Value>) -> (GitHubClient, Self) {
            let github = Self {
                cost,
                asked: Arc::default(),
            };
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
            let address = listener.local_addr().expect("it is bound");
            let router = Router::new()
                .route("/graphql", post(Self::answer))
                .with_state(github.clone());
            tokio::spawn(async move { axum::serve(listener, router).await });
            let client = GitHubClient::new(GitHubClientConfig {
                api_url: format!("http://{address}"),
                ..GitHubClientConfig::default()
            })
            .expect("a client");
            *client.token.lock().await = Some("a token".into());
            (client, github)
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
            Json(json!({ "data": data }))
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

    /// What the five questions of the port took, each asked once.
    async fn spent_on_each_question(client: &GitHubClient) -> [Spent; 5] {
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
        let answered = "GitHub answered";
        [
            client.pull_requests(&pages).await.expect(answered).spent,
            client.merged_from(&[branch]).await.expect(answered).spent,
            client.items(4, &[widgets()]).await.expect(answered).spent,
            client
                .titles(&["login".into()], &[widgets()])
                .await
                .expect(answered)
                .spent,
            client.item_text(4, &widgets()).await.expect(answered).spent,
        ]
    }

    #[tokio::test]
    async fn each_question_asks_what_it_costs_and_its_answer_says_it() {
        let cost = json!({
            "cost": 1, "limit": 5000, "remaining": 4943, "resetAt": "2026-12-28T14:51:53Z",
        });
        let (client, github) = GitHub::serve(Some(cost)).await;

        let spent = spent_on_each_question(&client).await;

        let resets_at = chrono::Utc
            .with_ymd_and_hms(2026, 12, 28, 14, 51, 53)
            .unwrap();
        let left = Budget {
            limit: 5000,
            remaining: 4943,
            resets_at,
        };
        assert_eq!(spent, [Spent::Points { cost: 1, left }; 5]);
        let asked = github.asked();
        assert_eq!(asked.len(), 5, "one request for each question");
        for query in asked {
            assert_eq!(query.matches(RATE_LIMIT).count(), 1, "{query}");
        }
    }

    #[tokio::test]
    async fn an_answer_that_does_not_say_what_it_cost_is_an_answer() {
        let (client, github) = GitHub::serve(None).await;

        assert_eq!(spent_on_each_question(&client).await, [Spent::NotSaid; 5]);
        assert_eq!(github.asked().len(), 5);
    }

    #[tokio::test]
    async fn a_question_about_nothing_is_not_asked_and_took_nothing() {
        const TOO_LARGE: u64 = 1 << 40;
        let (client, github) = GitHub::serve(None).await;
        let no_word = ["---".to_owned()];

        let of_no_branch = client.merged_from(&[]).await.expect("no question").spent;
        let in_no_repository = client.items(4, &[]).await.expect("no question").spent;
        let of_no_number = client.items(TOO_LARGE, &[widgets()]).await;
        let of_no_word = client.titles(&no_word, &[widgets()]).await;
        let text_of_no_number = client.item_text(TOO_LARGE, &widgets()).await;

        assert_eq!(
            [
                of_no_branch,
                in_no_repository,
                of_no_number.expect("no question").spent,
                of_no_word.expect("no question").spent,
                text_of_no_number.expect("no question").spent,
            ],
            [Spent::Nothing; 5]
        );
        assert_eq!(github.asked(), Vec::<String>::new());
    }
}
