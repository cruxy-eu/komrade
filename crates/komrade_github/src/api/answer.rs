//! What an answer of GitHub means: its status, the headers that say something about waiting, and its body.

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use exn::{Exn, ResultExt};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::spent::{Answer, Spent};
use super::{
    AskError, CommitChecks, Cursor, FoundPullRequests, ListPage, OpenPullRequest, Pages,
    RepositoryName, StackPlace,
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

const UNAUTHORIZED: u16 = 401;
const FORBIDDEN: u16 = 403;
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
    pub(super) spent: Spent,
}

/// What GitHub says went wrong with a part of an answer.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct GraphError {
    #[serde(rename = "type")]
    pub(super) kind: Option<String>,
    pub(super) message: String,
}

#[derive(Deserialize)]
struct Data {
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
struct Contexts {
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
    /// What this answer says to the question for `pages`, read at `now`.
    pub(crate) fn read(
        &self,
        pages: &Pages,
        now: DateTime<Utc>,
        wait_when_unsaid: Duration,
    ) -> exn::Result<Answer<FoundPullRequests>, AskError> {
        let said = self.said::<Data>(now, wait_when_unsaid)?;
        let page = |asked: bool, list: Option<List>| match (asked, list) {
            (false, _) => Ok(None),
            (true, Some(list)) => list_page(list).or_raise(unreadable).map(Some),
            (true, None) => Err(Exn::new(UnreadableBody::ListMissing {
                messages: messages(&said.errors),
            })
            .raise(unreadable())),
        };
        Ok(Answer {
            found: FoundPullRequests {
                opened: page(pages.opened.is_some(), said.data.opened)?,
                asking_review: page(pages.asking_review.is_some(), said.data.asking)?,
            },
            spent: said.spent,
        })
    }

    /// The data of this answer, read at `now`, what GitHub said went wrong next to it, and what the question cost.
    ///
    /// GitHub says how long to wait in one of three ways, and they are read in its order:
    /// a `Retry-After`, a rate limit that ran out with the moment it is reset,
    /// and a refusal that names a rate limit and no time, which asks for `wait_when_unsaid`.
    /// It refuses with a status, and also with the status `200` and an error in place of the data.
    pub(super) fn said<T: DeserializeOwned>(
        &self,
        now: DateTime<Utc>,
        wait_when_unsaid: Duration,
    ) -> exn::Result<Said<T>, AskError> {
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
        let Some(mut data) = body.data else {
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
        let spent = Spent::take_from(&mut data);
        Ok(Said {
            data: serde_json::from_value(data)
                .or_raise(|| UnreadableBody::NotTheJson)
                .or_raise(unreadable)?,
            errors: body.errors,
            spent,
        })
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
    fn names_a_rate_limit(&self) -> bool {
        self.kind.as_deref() == Some(RATE_LIMITED)
            || self.message.to_lowercase().contains("rate limit")
    }
}

/// A page of a list, with the pull requests of it that are open and that the login may read.
fn list_page(list: List) -> exn::Result<ListPage, UnreadableBody> {
    /// What GitHub calls the state of an open pull request. A list can be behind, and name one that is not.
    const OPEN: &str = "OPEN";

    let pull_requests = list
        .nodes
        .into_iter()
        .flatten()
        .filter(|node| node.state == OPEN)
        .map(pull_request)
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

fn pull_request(node: Node) -> exn::Result<OpenPullRequest, UnreadableBody> {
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
        checks: node.status_check_rollup.map(checks).unwrap_or_default(),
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
fn checks(rollup: Rollup) -> CommitChecks {
    let mut checks = CommitChecks::default();
    let counts = [
        rollup.contexts.check_run_counts_by_state,
        rollup.contexts.status_context_counts_by_state,
    ];
    for Count { state, count } in counts.into_iter().flatten().flatten() {
        let of_this_kind = match state.as_str() {
            "SUCCESS" | "NEUTRAL" | "SKIPPED" | "COMPLETED" => &mut checks.passed,
            "IN_PROGRESS" | "PENDING" | "QUEUED" | "WAITING" | "EXPECTED" => &mut checks.running,
            _ => &mut checks.failed,
        };
        *of_this_kind += count;
    }
    checks
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::super::{Budget, Page};
    use super::*;

    const WAIT_WHEN_UNSAID: Duration = Duration::from_secs(60);
    const OK: u16 = 200;
    const HEAD: &str = "1111111111111111111111111111111111111111";
    const NEXT_PAGE: &str = "Y3Vyc29yOjI=";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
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
            checks: CommitChecks::default(),
            stack: None,
        }
    }

    fn read(response: &Response, pages: &Pages) -> Result<FoundPullRequests, AskError> {
        response
            .read(pages, now(), WAIT_WHEN_UNSAID)
            .map(|answer| answer.found)
            .map_err(|error| (*error).clone())
    }

    #[test]
    fn an_answer_is_read_whether_it_says_what_the_question_cost_or_not() {
        let answered = |rate_limit: &str| {
            let list = list(&[node("OPEN", "null")], None);
            let body =
                format!(r#"{{ "data": {{ {rate_limit} "opened": {list}, "asking": {list} }} }}"#);
            let read = answer(OK, &body).read(&both_lists(), now(), WAIT_WHEN_UNSAID);
            read.expect("the lists are there")
        };

        let said = answered(
            r#""rateLimit": { "cost": 1, "limit": 5000, "remaining": 4943, "resetAt": "2026-11-30T09:51:53Z" },"#,
        );
        let cost_alone = answered(r#""rateLimit": { "cost": 1 },"#);
        let not_said = answered("");

        let left = Budget {
            limit: 5000,
            remaining: 4943,
            resets_at: Utc.with_ymd_and_hms(2026, 11, 30, 9, 51, 53).unwrap(),
        };
        assert_eq!(said.spent, Spent::Points { cost: 1, left });
        assert_eq!(
            [cost_alone.spent, not_said.spent],
            [Spent::NotSaid, Spent::NotSaid]
        );
        assert_eq!(
            said.found.opened,
            the_page_of(pull_request()),
            "the pull requests are read next to it"
        );
        assert_eq!(
            [&cost_alone.found, &not_said.found],
            [&said.found, &said.found]
        );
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
            CommitChecks {
                passed: 5,
                failed: 3,
                running: 4,
            }
        );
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

        assert_eq!(
            read(
                &answer(UNAUTHORIZED, r#"{ "message": "Bad credentials" }"#),
                &both_lists()
            ),
            Err(AskError::NotSignedIn)
        );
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
