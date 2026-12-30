//! What an answer of GitHub means: its status, the headers that say something about waiting, and its body.

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use exn::{Exn, ResultExt};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::spent::{Answer, RATE_LIMIT_NAME, Spent};
use super::{
    AskError, CommitChecks, Cursor, FoundPullRequests, ListPage, MergeError, OpenPullRequest,
    Pages, RepositoryName, StackPlace,
};

/// An answer of GitHub as it arrived, with the headers that are read.
#[derive(Debug, Clone, Default)]
pub(crate) struct Response {
    pub(crate) status: u16,
    /// `Retry-After`: the seconds to wait.
    pub(crate) retry_after: Option<String>,
    /// `X-RateLimit-Remaining`: the points left until the limit is reset.
    pub(crate) rate_limit_remaining: Option<String>,
    /// `X-RateLimit-Reset`: when the limit is reset, in seconds since 1970.
    pub(crate) rate_limit_reset: Option<String>,
    pub(crate) body: Vec<u8>,
}

/// Why a body is not the answer to the question.
#[derive(Debug, thiserror::Error)]
enum UnreadableBody {
    #[error("the answer is not the JSON that was asked for")]
    NotTheJson,
    #[error("the answer holds no data: {messages}")]
    Refused { messages: String },
    #[error("the answer lacks a list that was asked for: {messages}")]
    ListMissing { messages: String },
    #[error("`{name}` names no repository")]
    NoRepository { name: String },
}

const OK: u16 = 200;
const UNAUTHORIZED: u16 = 401;
const FORBIDDEN: u16 = 403;
const NOT_FOUND: u16 = 404;
/// The head that a merge names is not the one of its pull request.
const CONFLICT: u16 = 409;
const TOO_MANY_REQUESTS: u16 = 429;

/// What GitHub calls the error of a rate limit that ran out, in an answer with the status `200`.
const RATE_LIMITED: &str = "RATE_LIMITED";

/// The body of an answer to a GraphQL query.
#[derive(Deserialize)]
struct Body {
    data: Option<Value>,
    #[serde(default)]
    errors: Vec<GraphError>,
}

/// What an answer says that is no refusal.
pub(super) struct Said<T> {
    pub(super) data: T,
    /// What went wrong with a part of it.
    pub(super) errors: Vec<GraphError>,
}

/// What GitHub says went wrong with a part of an answer.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct GraphError {
    #[serde(rename = "type")]
    pub(super) kind: Option<String>,
    pub(super) message: String,
    /// The names that lead to that part, from the top of the data. Any value is taken: an answer is not lost for it.
    #[serde(default)]
    pub(super) path: Value,
}

/// The data of an answer to the question for the lists.
#[derive(Deserialize)]
pub(super) struct Data {
    opened: Option<List>,
    asking: Option<List>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct List {
    page_info: PageInfo,
    /// A pull request that the login may not read is `null`, with an error next to the data.
    nodes: Vec<Option<Node>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    number: u64,
    title: String,
    is_draft: bool,
    state: String,
    updated_at: DateTime<Utc>,
    url: String,
    /// `null` when the account that opened it is gone.
    author: Option<Author>,
    repository: NodeRepository,
    head_ref_name: String,
    head_ref_oid: String,
    base_ref_name: String,
    is_cross_repository: bool,
    /// `null` when its head has no check at all.
    status_check_rollup: Option<Rollup>,
    /// `null` when it is in no stack.
    #[serde(default)]
    stack: Option<NodeStack>,
    /// `null` when it is in no stack.
    #[serde(default)]
    stack_entry: Option<NodeStackEntry>,
}

#[derive(Deserialize)]
struct NodeStack {
    id: String,
    size: u32,
}

#[derive(Deserialize)]
struct NodeStackEntry {
    position: u32,
}

#[derive(Deserialize)]
pub(super) struct Author {
    login: String,
}

impl Author {
    /// The login of `author`, which GitHub does not say of an account that is gone.
    pub(super) fn login_of(author: Option<Self>) -> String {
        /// The login GitHub shows for such an account.
        const GHOST: &str = "ghost";
        author.map_or_else(|| GHOST.into(), |author| author.login)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NodeRepository {
    name_with_owner: String,
    url: String,
}

#[derive(Deserialize)]
struct Rollup {
    contexts: Contexts,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Contexts {
    #[serde(default)]
    check_run_counts_by_state: Option<Vec<Count>>,
    #[serde(default)]
    status_context_counts_by_state: Option<Vec<Count>>,
}

#[derive(Deserialize)]
struct Count {
    state: String,
    count: u32,
}

impl Response {
    /// The data of this answer, read at `now`, what GitHub said went wrong next to it, and what the question cost,
    /// which is also said when the data is not what was asked for.
    pub(super) fn said<T: DeserializeOwned>(
        &self,
        now: DateTime<Utc>,
        wait_when_unsaid: Duration,
    ) -> Answer<Said<T>> {
        let (mut data, mut errors) = match self.data(now, wait_when_unsaid) {
            Ok(it) => it,
            Err(error) => {
                return Answer {
                    found: Err(error),
                    spent: Spent::NotSaid,
                };
            }
        };
        let spent = Spent::take_from(&mut data);
        errors.retain(|error| !error.is_about_the_cost());
        let data = serde_json::from_value(data)
            .or_raise(|| UnreadableBody::NotTheJson)
            .or_raise(unreadable);
        Answer {
            found: data.map(|data| Said { data, errors }),
            spent,
        }
    }

    /// What came of a merge that was asked for at `now`.
    pub(super) fn merged(
        &self,
        now: DateTime<Utc>,
        wait_when_unsaid: Duration,
    ) -> Result<(), MergeError> {
        /// What GitHub says of a merge.
        #[derive(Deserialize)]
        struct Merged {
            merged: bool,
        }
        let not_known = |reason: String| MergeError::NotKnown { reason };
        let refusal = serde_json::from_slice::<GraphError>(&self.body).ok();
        match self.status {
            OK => match serde_json::from_slice::<Merged>(&self.body) {
                Ok(Merged { merged: true }) => Ok(()),
                Ok(Merged { merged: false }) | Err(_) => {
                    Err(not_known("GitHub's answer could not be read".into()))
                }
            },
            UNAUTHORIZED => Err(MergeError::NotAsked {
                error: AskError::NotSignedIn,
            }),
            status @ (FORBIDDEN | TOO_MANY_REQUESTS) => {
                let for_a_limit = status == TOO_MANY_REQUESTS
                    || refusal.is_some_and(|it| it.names_a_rate_limit());
                let wait = self.wait(now, wait_when_unsaid, for_a_limit);
                let no_right = MergeError::NoRight;
                Err(wait.map_or(no_right, |error| MergeError::NotAsked { error }))
            }
            NOT_FOUND => Err(MergeError::NotThere),
            CONFLICT => Err(MergeError::AnotherHead),
            // The repository is called otherwise now. GitHub did nothing, and nobody goes after it with a merge.
            status if (300..400).contains(&status) => Err(MergeError::Refused {
                reason: "the repository moved".into(),
            }),
            status if (400..500).contains(&status) => Err(MergeError::Refused {
                reason: refusal.map_or_else(
                    || format!("it answered {status}"),
                    |refusal| said(&refusal).to_owned(),
                ),
            }),
            status => Err(not_known(format!("GitHub answered {status}"))),
        }
    }

    /// The data of this answer as it arrived, and what GitHub said went wrong with a part of it.
    ///
    /// GitHub says how long to wait in one of three ways, and they are read in its order:
    /// a `Retry-After`, a rate limit that ran out with the moment it is reset,
    /// and a refusal that names a rate limit and no time, which asks for `wait_when_unsaid`.
    /// It refuses with a status, and also with the status `200` and an error in place of the data.
    fn data(
        &self,
        now: DateTime<Utc>,
        wait_when_unsaid: Duration,
    ) -> exn::Result<(Value, Vec<GraphError>), AskError> {
        match self.status {
            status if (200..300).contains(&status) => {}
            UNAUTHORIZED => return Err(Exn::new(AskError::NotSignedIn)),
            status @ (FORBIDDEN | TOO_MANY_REQUESTS) => {
                let refused_for_a_limit = status == TOO_MANY_REQUESTS
                    || serde_json::from_slice::<GraphError>(&self.body)
                        .is_ok_and(|refusal| refusal.names_a_rate_limit());
                return Err(Exn::new(
                    self.wait(now, wait_when_unsaid, refused_for_a_limit)
                        .unwrap_or_else(|| answered(status)),
                ));
            }
            status => return Err(Exn::new(answered(status))),
        }
        let body: Body = serde_json::from_slice(&self.body)
            .or_raise(|| UnreadableBody::NotTheJson)
            .or_raise(unreadable)?;
        let Some(data) = body.data else {
            let refused_for_a_limit = body.errors.iter().any(GraphError::names_a_rate_limit);
            if let Some(wait) = self.wait(now, wait_when_unsaid, refused_for_a_limit) {
                return Err(Exn::new(wait));
            }
            return Err(Exn::new(UnreadableBody::Refused {
                messages: messages(&body.errors),
            })
            .raise(AskError::Unreachable {
                reason: "GitHub refused the question".into(),
            }));
        };
        Ok((data, body.errors))
    }

    /// Until when GitHub asks to wait, when it does.
    fn wait(
        &self,
        now: DateTime<Utc>,
        wait_when_unsaid: Duration,
        refused_for_a_limit: bool,
    ) -> Option<AskError> {
        let seconds = |header: &Option<String>| header.as_deref()?.trim().parse::<i64>().ok();
        if let Some(wait) = seconds(&self.retry_after).and_then(TimeDelta::try_seconds) {
            return Some(AskError::AskedToWait { until: now + wait });
        }
        let reset = seconds(&self.rate_limit_reset)
            .and_then(|reset| DateTime::from_timestamp(reset, 0))
            .filter(|_| seconds(&self.rate_limit_remaining) == Some(0));
        if let Some(until) = reset {
            return Some(AskError::AskedToWait { until });
        }
        refused_for_a_limit.then(|| AskError::AskedToWait {
            until: now + wait_when_unsaid,
        })
    }
}

/// The lists that `said` has, of which each that `pages` names has to be there.
pub(super) fn found(said: Said<Data>, pages: &Pages) -> exn::Result<FoundPullRequests, AskError> {
    let page = |asked: bool, name: &str, list: Option<List>| match (asked, list) {
        (false, _) => Ok(None),
        (true, Some(list)) => list_page(list, name, &said.errors)
            .or_raise(unreadable)
            .map(Some),
        (true, None) => Err(Exn::new(UnreadableBody::ListMissing {
            messages: messages(&said.errors),
        })
        .raise(unreadable())),
    };
    Ok(FoundPullRequests {
        opened: page(pages.opened.is_some(), "opened", said.data.opened)?,
        asking_review: page(pages.asking_review.is_some(), "asking", said.data.asking)?,
    })
}

/// What `errors` say, in the words of GitHub.
fn messages(errors: &[GraphError]) -> String {
    let messages: Vec<&str> = errors.iter().map(|it| it.message.as_str()).collect();
    messages.join("; ")
}

fn unreadable() -> AskError {
    AskError::Unreachable {
        reason: "GitHub's answer could not be read".into(),
    }
}

fn answered(status: u16) -> AskError {
    AskError::Unreachable {
        reason: format!("GitHub answered {status}"),
    }
}

impl GraphError {
    /// Whether it is the cost alone that went wrong, which nobody asked for.
    fn is_about_the_cost(&self) -> bool {
        self.path.get(0).and_then(Value::as_str) == Some(RATE_LIMIT_NAME)
    }

    /// Which of the lists of open pull requests it is about.
    pub(super) fn list(&self) -> &'static str {
        match self.path.get(0).and_then(Value::as_str) {
            Some("opened") => "the pull requests that I opened",
            Some("asking") => "the pull requests that ask for my review",
            _ => "the lists of open pull requests",
        }
    }

    fn names_a_rate_limit(&self) -> bool {
        self.kind.as_deref() == Some(RATE_LIMITED)
            || self.message.to_lowercase().contains("rate limit")
    }
}

/// A page of the list that the question calls `name`, with the pull requests of it that are open and that the login may
/// read. `errors` say what went wrong with a part of one.
fn list_page(
    list: List,
    name: &str,
    errors: &[GraphError],
) -> exn::Result<ListPage, UnreadableBody> {
    /// What GitHub calls the state of an open pull request. A list can be behind, and name one that is not.
    const OPEN: &str = "OPEN";

    let pull_requests = list
        .nodes
        .into_iter()
        .enumerate()
        .filter_map(|(at, node)| Some((at, node?)))
        .filter(|(_, node)| node.state == OPEN)
        .map(|(at, node)| {
            let is_about_its_checks = |error: &GraphError| {
                let to = [
                    &json!(name),
                    &json!("nodes"),
                    &json!(at),
                    &json!("statusCheckRollup"),
                ];
                error
                    .path
                    .as_array()
                    .is_some_and(|path| path.iter().take(4).eq(to))
            };
            let checks_are = if errors.iter().any(is_about_its_checks) {
                ChecksAre::Refused
            } else {
                ChecksAre::Said
            };
            pull_request(node, checks_are)
        })
        .collect::<exn::Result<_, UnreadableBody>>()?;
    Ok(ListPage {
        pull_requests,
        next: list
            .page_info
            .end_cursor
            .filter(|_| list.page_info.has_next_page)
            .map(Cursor::new),
    })
}

/// Whether GitHub said how the checks of a pull request stand. Without any it says `null`, and next to an error too.
#[derive(Clone, Copy)]
enum ChecksAre {
    Said,
    Refused,
}

fn pull_request(node: Node, checks_are: ChecksAre) -> exn::Result<OpenPullRequest, UnreadableBody> {
    let name = node.repository.name_with_owner;
    let repository = match name.split_once('/') {
        Some((owner, name)) if !owner.is_empty() && !name.is_empty() => RepositoryName {
            owner: owner.into(),
            name: name.into(),
        },
        _ => return Err(Exn::new(UnreadableBody::NoRepository { name })),
    };
    Ok(OpenPullRequest {
        repository,
        number: node.number,
        title: node.title,
        author: Author::login_of(node.author),
        draft: node.is_draft,
        head: node.head_ref_name,
        head_commit: node.head_ref_oid,
        base: node.base_ref_name,
        from_fork: node.is_cross_repository,
        updated_at: node.updated_at,
        url: node.url,
        clone_url: format!("{}.git", node.repository.url),
        checks: match (checks_are, node.status_check_rollup) {
            (ChecksAre::Refused, _) => None,
            (ChecksAre::Said, Some(rollup)) => Some(checks(rollup.contexts)),
            (ChecksAre::Said, None) => Some(CommitChecks::default()),
        },
        stack: node
            .stack
            .zip(node.stack_entry)
            .map(|(stack, entry)| StackPlace {
                stack: stack.id,
                position: entry.position,
                size: stack.size,
            }),
    })
}

/// How the checks stand, from how many check runs and how many statuses are in each state.
pub(super) fn checks(contexts: Contexts) -> CommitChecks {
    let mut checks = CommitChecks::default();
    let counts = [
        contexts.check_run_counts_by_state,
        contexts.status_context_counts_by_state,
    ];
    for Count { state, count } in counts.into_iter().flatten().flatten() {
        let of_this_state = match check_state(&state) {
            CheckState::Passed => &mut checks.passed,
            CheckState::Running => &mut checks.running,
            CheckState::Failed => &mut checks.failed,
        };
        *of_this_state += count;
    }
    checks
}

/// How a check stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    /// It ended well, or was skipped.
    Passed,
    /// It ended any other way.
    Failed,
    /// It has not ended.
    Running,
}

/// What GitHub means by the `state` of a check run or a status, or by how a check run ended.
pub(super) fn check_state(state: &str) -> CheckState {
    match state {
        "SUCCESS" | "NEUTRAL" | "SKIPPED" | "COMPLETED" => CheckState::Passed,
        "IN_PROGRESS" | "PENDING" | "QUEUED" | "WAITING" | "EXPECTED" | "REQUESTED" => {
            CheckState::Running
        }
        _ => CheckState::Failed,
    }
}

/// What it means that an answer names nothing with the number that was asked for.
///
/// # Errors
///
/// `errors` say something else than that it is not there, as that the organization wants a sign-on first.
pub(super) fn nothing_there<T>(errors: &[GraphError]) -> Result<Option<T>, AskError> {
    /// What GitHub calls the error of a repository or a number that is not there.
    const NOT_FOUND: &str = "NOT_FOUND";

    let refused = errors
        .iter()
        .find(|error| error.kind.as_deref() != Some(NOT_FOUND));
    match refused {
        None => Ok(None),
        Some(error) => Err(AskError::Unreachable {
            reason: format!("GitHub refused the question: {}", said(error)),
        }),
    }
}

/// The words of `error`, or its kind when they hold a link, which may let whoever has it sign on as me.
fn said(error: &GraphError) -> &str {
    if error.message.contains("://") {
        return error.kind.as_deref().unwrap_or("it does not say why");
    }
    &error.message
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::super::{Budget, Page};
    use super::*;

    const WAIT_WHEN_UNSAID: Duration = Duration::from_secs(60);
    const HEAD: &str = "1111111111111111111111111111111111111111";
    const NEXT_PAGE: &str = "Y3Vyc29yOjI=";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
    }

    /// What GitHub says of a question that cost one point.
    const RATE_LIMIT: &str = r#""rateLimit": { "cost": 1, "limit": 5000, "remaining": 4943, "resetAt": "2026-11-30T09:51:53Z" }"#;

    /// What [`RATE_LIMIT`] is read as.
    fn one_point() -> Spent {
        let left = Budget {
            limit: 5000,
            remaining: 4943,
            resets_at: Utc.with_ymd_and_hms(2026, 11, 30, 9, 51, 53).unwrap(),
        };
        Spent::Points { cost: 1, left }
    }

    /// The first page of both lists.
    fn both_lists() -> Pages {
        let first_page = Page {
            first: 2,
            after: None,
        };
        Pages {
            opened: Some(first_page.clone()),
            asking_review: Some(first_page),
        }
    }

    /// An answer with `status` and `body`, and none of the headers that are read.
    fn answer(status: u16, body: &str) -> Response {
        Response {
            status,
            body: body.as_bytes().to_vec(),
            ..Response::default()
        }
    }

    /// Pull request 4 of `acme/widgets` as GitHub writes it, in `state`, with `rollup` for its checks,
    /// in no stack.
    fn node(state: &str, rollup: &str) -> String {
        node_in(state, rollup, "null", "null")
    }

    /// Pull request 4 of `acme/widgets` as GitHub writes it, with `stack` and `entry` for its place in a stack.
    fn node_in(state: &str, rollup: &str, stack: &str, entry: &str) -> String {
        format!(
            r#"{{
                "number": 4,
                "title": "add the login form",
                "isDraft": true,
                "state": "{state}",
                "updatedAt": "2026-11-30T08:30:00Z",
                "url": "https://github.com/acme/widgets/pull/4",
                "author": {{ "login": "someone" }},
                "repository": {{
                    "nameWithOwner": "acme/widgets",
                    "url": "https://github.com/acme/widgets"
                }},
                "headRefName": "feature/login",
                "headRefOid": "{HEAD}",
                "baseRefName": "main",
                "isCrossRepository": false,
                "stack": {stack},
                "stackEntry": {entry},
                "statusCheckRollup": {rollup}
            }}"#
        )
    }

    /// A page of a list as GitHub writes it, which goes on after `end_cursor` when there is one.
    fn list(nodes: &[String], end_cursor: Option<&str>) -> String {
        format!(
            r#"{{
                "pageInfo": {{ "hasNextPage": {}, "endCursor": {} }},
                "nodes": [{}]
            }}"#,
            end_cursor.is_some(),
            end_cursor.map_or("null".into(), |cursor| format!("\"{cursor}\"")),
            nodes.join(",")
        )
    }

    /// What review is handed of [`node`] when it is open and has no check.
    fn pull_request() -> OpenPullRequest {
        OpenPullRequest {
            repository: RepositoryName {
                owner: "acme".into(),
                name: "widgets".into(),
            },
            number: 4,
            title: "add the login form".into(),
            author: "someone".into(),
            draft: true,
            head: "feature/login".into(),
            head_commit: HEAD.into(),
            base: "main".into(),
            from_fork: false,
            updated_at: Utc.with_ymd_and_hms(2026, 11, 30, 8, 30, 0).unwrap(),
            url: "https://github.com/acme/widgets/pull/4".into(),
            clone_url: "https://github.com/acme/widgets.git".into(),
            checks: Some(CommitChecks::default()),
            stack: None,
        }
    }

    /// What `response` answers to the question for `pages`.
    fn answered(response: &Response, pages: &Pages) -> Answer<FoundPullRequests> {
        let said = response.said(now(), WAIT_WHEN_UNSAID);
        said.and_then(|said| found(said, pages))
    }

    fn read(response: &Response, pages: &Pages) -> Result<FoundPullRequests, AskError> {
        let answer = answered(response, pages);
        answer.found.map_err(|error| (*error).clone())
    }

    #[test]
    fn what_came_of_a_merge_is_a_case_each() {
        let merged = |status, body: &str| {
            let body = body.as_bytes().to_vec();
            let response = Response {
                status,
                body,
                ..Response::default()
            };
            response.merged(now(), WAIT_WHEN_UNSAID)
        };
        let not_known = |reason: &str| {
            Err(MergeError::NotKnown {
                reason: reason.into(),
            })
        };
        let refused = |reason: &str| {
            Err(MergeError::Refused {
                reason: reason.into(),
            })
        };
        let wait = AskError::AskedToWait {
            until: now() + WAIT_WHEN_UNSAID,
        };
        for (status, body, expected) in [
            (
                200,
                r#"{ "sha": "2222", "merged": true, "message": "Merged" }"#,
                Ok(()),
            ),
            (200, "{}", not_known("GitHub's answer could not be read")),
            (204, "", not_known("GitHub answered 204")),
            (
                401,
                "",
                Err(MergeError::NotAsked {
                    error: AskError::NotSignedIn,
                }),
            ),
            (
                403,
                r#"{ "message": "Must have push access" }"#,
                Err(MergeError::NoRight),
            ),
            (
                403,
                r#"{ "message": "You have exceeded a secondary rate limit" }"#,
                Err(MergeError::NotAsked { error: wait }),
            ),
            (307, "", refused("the repository moved")),
            (404, "", Err(MergeError::NotThere)),
            (
                405,
                r#"{ "message": "Merge queue is required" }"#,
                refused("Merge queue is required"),
            ),
            (
                405,
                r#"{ "message": "See https://github.com/a?token=b" }"#,
                refused("it does not say why"),
            ),
            (
                409,
                r#"{ "message": "Head branch was modified" }"#,
                Err(MergeError::AnotherHead),
            ),
            (422, "", refused("it answered 422")),
            // It may have been merged before that.
            (502, "", not_known("GitHub answered 502")),
        ] {
            assert_eq!(merged(status, body), expected, "{status} {body}");
        }
    }

    #[test]
    fn an_answer_is_read_whether_it_says_what_the_question_cost_or_not() {
        let with = |rate_limit: &str| {
            let list = list(&[node("OPEN", "null")], None);
            let body =
                format!(r#"{{ "data": {{ {rate_limit} "opened": {list}, "asking": {list} }} }}"#);
            let answer = answered(&answer(OK, &body), &both_lists());
            (answer.spent, answer.found.expect("the lists are there"))
        };

        let (said, lists) = with(&format!("{RATE_LIMIT},"));
        let cost_alone = with(r#""rateLimit": { "cost": 1 },"#);
        let not_said = with("");

        assert_eq!(said, one_point());
        assert_eq!(
            lists.opened,
            the_page_of(pull_request()),
            "the pull requests are read next to it"
        );
        assert_eq!(cost_alone, (Spent::NotSaid, lists.clone()));
        assert_eq!(not_said, (Spent::NotSaid, lists));
    }

    #[test]
    fn an_answer_that_is_of_no_use_says_what_the_question_cost_all_the_same() {
        let list = list(&[], None);
        let one_list_is_missing =
            format!(r#"{{ "data": {{ {RATE_LIMIT}, "opened": {list}, "asking": null }} }}"#);
        let not_what_was_asked_for =
            format!(r#"{{ "data": {{ {RATE_LIMIT}, "opened": 4, "asking": {list} }} }}"#);

        for body in [one_list_is_missing, not_what_was_asked_for] {
            let answer = answered(&answer(OK, &body), &both_lists());
            assert_eq!(answer.spent, one_point(), "{body}");
            assert_eq!(*answer.found.unwrap_err(), unreadable(), "{body}");
        }
    }

    fn the_page_of(pull_request: OpenPullRequest) -> Option<ListPage> {
        Some(ListPage {
            pull_requests: vec![pull_request],
            next: None,
        })
    }

    #[test]
    fn an_answer_holds_each_list_with_its_pull_requests_whole_and_the_cursor_of_its_next_page() {
        let body = format!(
            r#"{{ "data": {{ "opened": {}, "asking": {} }} }}"#,
            list(&[node("OPEN", "null")], Some(NEXT_PAGE)),
            list(&[], None),
        );

        assert_eq!(
            read(&answer(OK, &body), &both_lists()),
            Ok(FoundPullRequests {
                opened: Some(ListPage {
                    pull_requests: vec![pull_request()],
                    next: Some(Cursor::new(NEXT_PAGE)),
                }),
                asking_review: Some(ListPage {
                    pull_requests: Vec::new(),
                    next: None,
                }),
            })
        );
        assert_eq!(pull_request().head_ref(), "refs/pull/4/head");
    }

    #[test]
    fn a_list_that_was_not_asked_for_is_not_in_the_answer() {
        let opened_alone = Pages {
            asking_review: None,
            ..both_lists()
        };
        let body = format!(r#"{{ "data": {{ "opened": {} }} }}"#, list(&[], None));

        let found = read(&answer(OK, &body), &opened_alone).unwrap();

        assert_eq!(found.asking_review, None);
        assert!(found.opened.is_some());
    }

    #[test]
    fn a_pull_request_that_is_not_open_any_more_or_not_mine_to_read_is_left_out() {
        let body = format!(
            r#"{{
                "data": {{ "opened": {}, "asking": {} }},
                "errors": [{{ "type": "FORBIDDEN", "message": "Resource protected by organization SAML enforcement." }}]
            }}"#,
            list(&[node("MERGED", "null"), "null".into()], None),
            list(&[node("OPEN", "null")], None),
        );

        let found = read(&answer(OK, &body), &both_lists()).unwrap();

        assert_eq!(found.opened.unwrap().pull_requests, []);
        assert_eq!(found.asking_review.unwrap().pull_requests, [pull_request()]);
    }

    #[test]
    fn a_pull_request_of_a_stack_has_its_place_in_it() {
        let second_of_three = node_in(
            "OPEN",
            "null",
            r#"{ "id": "PRS_stack", "size": 3 }"#,
            r#"{ "position": 2 }"#,
        );
        let body = format!(
            r#"{{ "data": {{ "opened": {}, "asking": {} }} }}"#,
            list(&[second_of_three], None),
            list(&[node("OPEN", "null")], None),
        );

        let found = read(&answer(OK, &body), &both_lists()).unwrap();

        assert_eq!(
            found.opened.unwrap().pull_requests[0].stack,
            Some(StackPlace {
                stack: "PRS_stack".into(),
                position: 2,
                size: 3,
            })
        );
        assert_eq!(found.asking_review.unwrap().pull_requests[0].stack, None);
    }

    #[test]
    fn check_runs_and_statuses_count_as_passed_failed_or_running() {
        let rollup = r#"{
            "contexts": {
                "checkRunCountsByState": [
                    { "state": "SUCCESS", "count": 3 },
                    { "state": "SKIPPED", "count": 1 },
                    { "state": "FAILURE", "count": 1 },
                    { "state": "CANCELLED", "count": 1 },
                    { "state": "IN_PROGRESS", "count": 2 },
                    { "state": "QUEUED", "count": 1 }
                ],
                "statusContextCountsByState": [
                    { "state": "SUCCESS", "count": 1 },
                    { "state": "ERROR", "count": 1 },
                    { "state": "PENDING", "count": 1 }
                ]
            }
        }"#;
        let body = format!(
            r#"{{ "data": {{ "opened": {}, "asking": {} }} }}"#,
            list(&[node("OPEN", rollup)], None),
            list(&[], None),
        );

        let found = read(&answer(OK, &body), &both_lists()).unwrap();

        assert_eq!(
            found.opened.unwrap().pull_requests[0].checks,
            Some(CommitChecks {
                passed: 5,
                failed: 3,
                running: 4,
            })
        );
    }

    #[test]
    fn checks_that_may_not_be_read_are_never_no_checks() {
        let body = format!(
            r#"{{
                "data": {{ "opened": {}, "asking": {} }},
                "errors": [{{
                    "type": "FORBIDDEN",
                    "message": "Resource not accessible",
                    "path": ["opened", "nodes", 1, "statusCheckRollup"]
                }}]
            }}"#,
            list(
                &["null".into(), node("OPEN", "null"), node("OPEN", "null")],
                None
            ),
            list(&[node("OPEN", "null"), node("OPEN", "null")], None),
        );

        let found = read(&answer(OK, &body), &both_lists()).unwrap();

        let checks = |page: Option<ListPage>| {
            let of_each = page.unwrap().pull_requests.into_iter();
            of_each.map(|it| it.checks).collect::<Vec<_>>()
        };
        let none = Some(CommitChecks::default());
        assert_eq!(checks(found.opened), [None, none]);
        assert_eq!(checks(found.asking_review), [none, none]);
    }

    #[test]
    fn github_says_how_long_to_wait_with_a_status_or_with_an_error_in_place_of_the_data() {
        const FORBIDDEN: u16 = 403;
        const TOO_MANY_REQUESTS: u16 = 429;
        const RESET: i64 = 1_796_029_200;
        let asked_to_wait = |response: Response| match read(&response, &both_lists()) {
            Err(AskError::AskedToWait { until }) => until,
            other => panic!("GitHub asked to wait: {other:?}"),
        };

        let retry_after = Response {
            retry_after: Some("120".into()),
            ..answer(FORBIDDEN, "")
        };
        assert_eq!(
            asked_to_wait(retry_after),
            now() + TimeDelta::seconds(120),
            "a `Retry-After` counts from now"
        );

        let limit_ran_out = Response {
            rate_limit_remaining: Some("0".into()),
            rate_limit_reset: Some(RESET.to_string()),
            ..answer(
                OK,
                r#"{ "errors": [{ "type": "RATE_LIMITED", "message": "API rate limit exceeded" }] }"#,
            )
        };
        assert_eq!(
            asked_to_wait(limit_ran_out),
            DateTime::from_timestamp(RESET, 0).unwrap()
        );

        let no_time_named = answer(
            FORBIDDEN,
            r#"{ "message": "You have exceeded a secondary rate limit." }"#,
        );
        assert_eq!(asked_to_wait(no_time_named), now() + WAIT_WHEN_UNSAID);
        assert_eq!(
            asked_to_wait(answer(TOO_MANY_REQUESTS, "")),
            now() + WAIT_WHEN_UNSAID
        );
    }

    #[test]
    fn a_token_that_github_does_not_take_is_not_signed_in() {
        const UNAUTHORIZED: u16 = 401;

        let refused = answer(UNAUTHORIZED, r#"{ "message": "Bad credentials" }"#);
        let answer = answered(&refused, &both_lists());

        assert_eq!(*answer.found.unwrap_err(), AskError::NotSignedIn);
        assert_eq!(answer.spent, Spent::NotSaid, "it was asked");
    }

    #[test]
    fn an_answer_without_what_was_asked_for_is_unreachable_and_says_why() {
        const BAD_GATEWAY: u16 = 502;
        let reason = |response: Response| match read(&response, &both_lists()) {
            Err(AskError::Unreachable { reason }) => reason,
            other => panic!("GitHub gave no answer: {other:?}"),
        };

        let refused = answer(
            OK,
            r#"{ "data": null, "errors": [{ "message": "Something went wrong" }] }"#,
        );
        assert_eq!(reason(refused), "GitHub refused the question");

        let one_list_missing = format!(
            r#"{{ "data": {{ "opened": {}, "asking": null }}, "errors": [{{ "message": "timeout" }}] }}"#,
            list(&[], None)
        );
        assert_eq!(
            reason(answer(OK, &one_list_missing)),
            "GitHub's answer could not be read"
        );
        assert_eq!(
            reason(answer(OK, "<html>")),
            "GitHub's answer could not be read"
        );
        assert_eq!(reason(answer(BAD_GATEWAY, "")), "GitHub answered 502");
    }
}
