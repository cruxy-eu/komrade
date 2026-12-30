//! Whether a pull request can be merged, how, and the merge itself: the one thing that komrade writes on GitHub.
//!
//! GitHub also has a newer call, `merge-async`. For a pull request of a stack it merges every open one below it too, at
//! heads that nobody named, so it is not used.

use std::fmt;

use serde::Deserialize;
use serde_json::{Value, json};

use super::answer::{self, CheckState, GraphError, check_state, nothing_there};
use super::content;
use super::{Answer, AskError, RepositoryName};

const QUERY: &str = "query ($owner: String!, $name: String!, $number: Int!) {
  rateLimit { cost limit remaining resetAt }
  repository(owner: $owner, name: $name) {
    nameWithOwner
    viewerPermission
    viewerDefaultMergeMethod
    pullRequest(number: $number) {
      state
      isDraft
      headRefOid
      baseRefName
      mergeable
      mergeStateStatus
      isMergeQueueEnabled
      reviewDecision
      latestOpinionatedReviews(first: 100) { pageInfo { hasNextPage } nodes { state } }
      statusCheckRollup {
        state
        contexts(first: 100) {
          totalCount
          checkRunCountsByState { state count }
          statusContextCountsByState { state count }
          nodes {
            __typename
            ... on CheckRun {
              name
              status
              conclusion
              detailsUrl
              startedAt
              checkSuite { id app { slug } workflowRun { event workflow { name resourcePath } } }
            }
            ... on StatusContext {
              context
              state
              targetUrl
            }
          }
        }
      }
    }
  }
}";

/// GitHub as its login merges there. It is apart from [`GitHubApi`](super::GitHubApi), whose questions change nothing.
pub trait GitHubMerges: Send + Sync {
    /// Whether the pull request `number` of `repository` can be merged now, and how. `None` when none that the login may
    /// read has it. It is asked as the login that `gh` has now, and a merge right after it goes out as the same one, unless
    /// another question had `gh` asked again in between.
    fn mergeable(
        &self,
        number: u64,
        repository: &RepositoryName,
    ) -> impl Future<Output = Answer<Option<Mergeable>>> + Send;

    /// Sends `merge` to GitHub, once, and never again by itself. GitHub merges when the head is still the one it names.
    ///
    /// GitHub takes a merge past a rule from an administrator, by the same call and without a word, and into whatever
    /// base the pull request has by then. So whoever merges asks [`mergeable`](Self::mergeable) right before, and calls
    /// this only when nothing stands in the way. This asks nothing.
    ///
    /// Two merges of one pull request that overlap may have the second refused while the first goes through, so a
    /// refusal does not say that it is not merged.
    fn merge(&self, merge: &Merge) -> impl Future<Output = Result<(), MergeError>> + Send;
}

/// A merge of one pull request at one head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merge {
    pub repository: RepositoryName,
    pub number: u64,
    /// The commit that its head has to be at.
    pub head: FullCommitId,
    pub method: MergeMethod,
}

/// The whole name of a commit. GitHub merges whatever is there when it is told none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullCommitId(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("it is not the whole name of a commit")]
pub struct FullCommitIdError;

impl FullCommitId {
    /// # Errors
    ///
    /// It has not the 40 hexadecimal digits of SHA-1, or the 64 of SHA-256.
    pub fn new(name: impl Into<String>) -> Result<Self, FullCommitIdError> {
        let name = name.into();
        let is_whole = matches!(name.len(), 40 | 64);
        if is_whole && name.bytes().all(|it| it.is_ascii_hexdigit()) {
            return Ok(Self(name.to_ascii_lowercase()));
        }
        Err(FullCommitIdError)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FullCommitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What GitHub says of a pull request that somebody wants to merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mergeable {
    /// What its repository is called now, `acme/widgets`: GitHub answers to an older name too.
    pub repository: String,
    /// The commit that its head is at, or was at when it was merged.
    pub head: String,
    /// The branch that it merges into.
    pub base: String,
    /// The one that the login used last in the repository, or else the one that the repository prefers.
    pub method: MergeMethod,
    pub stands: MergeStands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

impl MergeMethod {
    /// What the call that merges names it.
    fn name(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Squash => "squash",
            Self::Rebase => "rebase",
        }
    }
}

/// Whether a pull request can be merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeStands {
    /// Nothing does.
    Ready {
        checks: HeadChecksAre,
        reviews: ReviewsAre,
    },
    Merged,
    Stopped {
        by: StopsMerge,
    },
}

/// What stands in the way of a merge first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopsMerge {
    /// It was closed, and not merged.
    Closed,
    /// The login may not write there.
    NoRight,
    Draft,
    Conflicts,
    /// A rule wants the commits of its base in it first.
    Behind,
    /// Its base takes what is merged from a queue alone.
    Queue,
    ChangesRequested,
    ReviewMissing,
    ChecksFailed,
    ChecksRunning,
    /// A rule that GitHub does not name here.
    Rule,
    /// GitHub still works it out.
    NotKnownYet,
}

impl fmt::Display for StopsMerge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Closed => "the pull request is closed",
            Self::NoRight => "the login may not merge there",
            Self::Draft => "the pull request is a draft",
            Self::Conflicts => "it has conflicts with its base",
            Self::Behind => "it lacks commits of its base that a rule wants in it",
            Self::Queue => "its base is merged into by a queue",
            Self::ChangesRequested => "a review asks for changes",
            Self::ReviewMissing => "a review is missing",
            Self::ChecksFailed => "a check failed that has to pass",
            Self::ChecksRunning => "a check still runs that has to pass",
            Self::Rule => "a rule of the repository stops it",
            Self::NotKnownYet => "GitHub still works out whether it can be merged",
        })
    }
}

/// How the checks of a head stand that can be merged: no rule asks for the ones that did not pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadChecksAre {
    /// It has none.
    NoChecks,
    Passed,
    /// One failed. Others may still run.
    Failed(FailedChecks),
    /// None failed as far as the sum of them says, and one still runs.
    Running(FailedChecks),
    /// GitHub left them out, or says that some did not pass and not which.
    NotSaid,
}

/// The checks of a head that failed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FailedChecks {
    /// By their names, in order, each with its workflow and what started that: `CI / test (push)`. A name is there twice
    /// when two of that name failed.
    pub named: Vec<String>,
    /// How many failed besides, which GitHub does not name: it hands out 100 checks at once, and none that the login may
    /// not read.
    pub unnamed: u32,
}

/// How the reviews stand of a pull request that can be merged: no rule asks for one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewsAre {
    /// None asks for changes. There may be none.
    NoneAgainst,
    /// The last word of somebody is that it needs changes.
    ChangesRequested,
    /// GitHub left them out, or has more than it was asked for.
    NotSaid,
}

/// Why nothing was merged, or why that is not known.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MergeError {
    /// GitHub was not asked, or did not take the question.
    #[error("{error}")]
    NotAsked { error: AskError },
    #[error("GitHub has no such pull request that the login can read")]
    NotThere,
    #[error("the login may not merge there")]
    NoRight,
    #[error("the head of the pull request is another commit now")]
    AnotherHead,
    /// This merge did nothing. Another one that was sent before may go through all the same. The reason is GitHub's own.
    #[error("GitHub refused to merge: {reason}")]
    Refused { reason: String },
    /// It was sent, and GitHub did not say what came of it.
    #[error("it is not known whether it was merged: {reason}")]
    NotKnown { reason: String },
}

pub(super) fn question(number: u64, repository: &RepositoryName) -> Value {
    json!({
        "query": QUERY,
        "variables": { "owner": repository.owner, "name": repository.name, "number": number },
    })
}

/// The path of the call that merges, and what is sent there.
pub(super) fn request(merge: &Merge) -> (String, Value) {
    let RepositoryName { owner, name } = &merge.repository;
    let path = format!("/repos/{owner}/{name}/pulls/{}/merge", merge.number);
    let body = json!({ "sha": merge.head.as_str(), "merge_method": merge.method.name() });
    (path, body)
}

#[derive(Deserialize)]
pub(super) struct Data {
    repository: Option<InRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InRepository {
    name_with_owner: String,
    viewer_permission: Option<Permission>,
    viewer_default_merge_method: MergeMethod,
    pull_request: Option<Node>,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Permission {
    Admin,
    Maintain,
    Write,
    #[serde(other)]
    Less,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    state: State,
    is_draft: bool,
    head_ref_oid: String,
    base_ref_name: String,
    mergeable: Conflicts,
    merge_state_status: Status,
    is_merge_queue_enabled: bool,
    review_decision: Option<Decision>,
    latest_opinionated_reviews: Option<Reviews>,
    /// `null` when its head has no check at all.
    status_check_rollup: Option<Rollup>,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum State {
    Open,
    Merged,
    Closed,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Conflicts {
    Mergeable,
    Conflicting,
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Status {
    Clean,
    HasHooks,
    /// A check that no rule asks for did not pass.
    Unstable,
    Dirty,
    Behind,
    Draft,
    Unknown,
    /// One that komrade does not know merges nothing.
    #[serde(other)]
    Blocked,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Decision {
    ChangesRequested,
    ReviewRequired,
    #[serde(other)]
    Approved,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reviews {
    page_info: MoreReviews,
    /// One that the login may not read is `null`.
    nodes: Option<Vec<Option<ReviewNode>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoreReviews {
    has_next_page: bool,
}

#[derive(Deserialize)]
struct ReviewNode {
    state: ReviewState,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum ReviewState {
    ChangesRequested,
    #[serde(other)]
    Other,
}

/// The checks that GitHub lists, and how many there are in each state.
#[derive(Deserialize)]
struct Contexts {
    #[serde(flatten)]
    listed: content::Contexts,
    #[serde(flatten)]
    counted: answer::Contexts,
}

#[derive(Deserialize)]
struct Rollup {
    state: String,
    contexts: Option<Contexts>,
}

/// What `data` says of the pull request, or `None` when none that the login may read has the number.
///
/// # Errors
///
/// `errors` say something else than that, as that the organization wants a sign-on first.
pub(super) fn found(data: Data, errors: &[GraphError]) -> Result<Option<Mergeable>, AskError> {
    let Some(repository) = data.repository else {
        return nothing_there(errors);
    };
    let Some(mut node) = repository.pull_request else {
        return nothing_there(errors);
    };
    let left_out = LeftOut::by(errors);
    Ok(Some(Mergeable {
        stands: stands(&mut node, repository.viewer_permission.as_ref(), left_out),
        repository: repository.name_with_owner,
        head: node.head_ref_oid,
        base: node.base_ref_name,
        method: repository.viewer_default_merge_method,
    }))
}

/// Whether GitHub went wrong on a part of its answer, which is `null` in it then as if there were nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftOut {
    Nothing,
    Something,
}

impl LeftOut {
    fn by(errors: &[GraphError]) -> Self {
        match errors {
            [] => Self::Nothing,
            _ => Self::Something,
        }
    }
}

/// What stands in the way first. GitHub lets an administrator merge what a rule blocks, by the same call, so what is
/// blocked has to be known before.
fn stands(node: &mut Node, permission: Option<&Permission>, left_out: LeftOut) -> MergeStands {
    let by = match node.state {
        State::Merged => return MergeStands::Merged,
        State::Open => match stops(node, permission) {
            Some(by) => by,
            None => {
                return MergeStands::Ready {
                    checks: checks(node, left_out),
                    reviews: reviews(node),
                };
            }
        },
        State::Closed => StopsMerge::Closed,
    };
    MergeStands::Stopped { by }
}

/// What stands in the way of one that is open.
fn stops(node: &Node, permission: Option<&Permission>) -> Option<StopsMerge> {
    match permission {
        Some(Permission::Admin | Permission::Maintain | Permission::Write) => {}
        Some(Permission::Less) | None => return Some(StopsMerge::NoRight),
    }
    if node.is_draft {
        return Some(StopsMerge::Draft);
    }
    match node.mergeable {
        Conflicts::Conflicting => return Some(StopsMerge::Conflicts),
        Conflicts::Unknown => return Some(StopsMerge::NotKnownYet),
        Conflicts::Mergeable => {}
    }
    if node.is_merge_queue_enabled {
        return Some(StopsMerge::Queue);
    }
    match node.merge_state_status {
        Status::Clean | Status::HasHooks | Status::Unstable => None,
        Status::Dirty => Some(StopsMerge::Conflicts),
        Status::Behind => Some(StopsMerge::Behind),
        Status::Draft => Some(StopsMerge::Draft),
        Status::Unknown => Some(StopsMerge::NotKnownYet),
        Status::Blocked => Some(blocked(node)),
    }
}

fn state_of_checks(node: &Node) -> Option<CheckState> {
    let checks = node.status_check_rollup.as_ref()?;
    Some(check_state(&checks.state))
}

fn checks(node: &mut Node, left_out: LeftOut) -> HeadChecksAre {
    let is_unstable = matches!(node.merge_state_status, Status::Unstable);
    match state_of_checks(node) {
        Some(CheckState::Failed) => {
            let mut failed = failed(node);
            if failed == FailedChecks::default() {
                // GitHub says that one did, and neither which nor how many.
                failed.unnamed = 1;
            }
            HeadChecksAre::Failed(failed)
        }
        Some(CheckState::Running) => HeadChecksAre::Running(failed(node)),
        Some(CheckState::Passed) | None if is_unstable => HeadChecksAre::NotSaid,
        Some(CheckState::Passed) => HeadChecksAre::Passed,
        None => match left_out {
            LeftOut::Nothing => HeadChecksAre::NoChecks,
            LeftOut::Something => HeadChecksAre::NotSaid,
        },
    }
}

/// The checks of the head that failed, as far as GitHub lists or counts them.
fn failed(node: &mut Node) -> FailedChecks {
    let checks = node.status_check_rollup.as_mut();
    let Some(contexts) = checks.and_then(|it| it.contexts.take()) else {
        return FailedChecks::default();
    };
    let counted = answer::checks(contexts.counted).failed;
    let (failed, read) = content::failed_checks(contexts.listed);
    let named = failed.into_iter().map(|it| match it.workflow {
        Some(workflow) => format!("{} / {} ({})", workflow.name, it.name, workflow.event),
        None => it.name,
    });
    let mut named: Vec<String> = named.collect();
    named.sort();
    FailedChecks {
        named,
        unnamed: counted.saturating_sub(u32::try_from(read).unwrap_or(u32::MAX)),
    }
}

fn reviews(node: &Node) -> ReviewsAre {
    if let Some(Decision::ChangesRequested) = node.review_decision {
        return ReviewsAre::ChangesRequested;
    }
    let reviews = node.latest_opinionated_reviews.as_ref();
    let Some((nodes, more)) = reviews.and_then(|it| Some((it.nodes.as_ref()?, &it.page_info)))
    else {
        return ReviewsAre::NotSaid;
    };
    let mut said = nodes.iter().flatten();
    if said.any(|it| matches!(it.state, ReviewState::ChangesRequested)) {
        return ReviewsAre::ChangesRequested;
    }
    match more.has_next_page || nodes.iter().any(Option::is_none) {
        true => ReviewsAre::NotSaid,
        false => ReviewsAre::NoneAgainst,
    }
}

fn blocked(node: &Node) -> StopsMerge {
    match node.review_decision {
        Some(Decision::ChangesRequested) => return StopsMerge::ChangesRequested,
        Some(Decision::ReviewRequired) => return StopsMerge::ReviewMissing,
        Some(Decision::Approved) | None => {}
    }
    match state_of_checks(node) {
        Some(CheckState::Failed) => StopsMerge::ChecksFailed,
        Some(CheckState::Running) => StopsMerge::ChecksRunning,
        Some(CheckState::Passed) | None => StopsMerge::Rule,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "1111111111111111111111111111111111111111";

    fn ready(checks: HeadChecksAre) -> MergeStands {
        let reviews = ReviewsAre::NoneAgainst;
        MergeStands::Ready { checks, reviews }
    }

    fn widgets() -> RepositoryName {
        RepositoryName {
            owner: "acme".into(),
            name: "widgets".into(),
        }
    }

    /// What GitHub answers of a pull request that can be merged, with `changes` in the repository and in it.
    fn answer(permission: &str, changes: &Value) -> Value {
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
            "statusCheckRollup": { "state": "SUCCESS" },
        });
        for (name, value) in changes.as_object().expect("an object") {
            pull_request[name] = value.clone();
        }
        json!({ "repository": {
            "nameWithOwner": "acme/widgets", "viewerPermission": permission,
            "viewerDefaultMergeMethod": "SQUASH",
            "pullRequest": pull_request,
        } })
    }

    fn read(data: Value) -> Option<Mergeable> {
        let data = serde_json::from_value(data).expect("the answer is read");
        found(data, &[]).expect("nothing went wrong")
    }

    #[test]
    fn a_pull_request_that_can_be_merged_says_its_head_and_the_method() {
        let expected = Mergeable {
            repository: "acme/widgets".into(),
            head: HEAD.into(),
            base: "main".into(),
            method: MergeMethod::Squash,
            stands: ready(HeadChecksAre::Passed),
        };
        assert_eq!(read(answer("WRITE", &json!({}))), Some(expected));
        for nothing in [
            json!({ "repository": null }),
            json!({ "repository": {
                "nameWithOwner": "acme/widgets", "viewerPermission": "READ", "viewerDefaultMergeMethod": "MERGE", "pullRequest": null,
            } }),
        ] {
            assert_eq!(read(nothing), None);
        }
    }

    #[test]
    fn what_stands_in_the_way_is_a_case_each() {
        let blocked = |more: Value| {
            let mut changes = json!({ "mergeStateStatus": "BLOCKED" });
            for (name, value) in more.as_object().expect("an object") {
                changes[name] = value.clone();
            }
            changes
        };
        for (changes, expected) in [
            (json!({ "state": "CLOSED" }), StopsMerge::Closed),
            (json!({ "isDraft": true }), StopsMerge::Draft),
            (json!({ "mergeable": "CONFLICTING" }), StopsMerge::Conflicts),
            (
                json!({ "mergeStateStatus": "DIRTY" }),
                StopsMerge::Conflicts,
            ),
            (
                json!({ "mergeable": "UNKNOWN", "mergeStateStatus": "UNKNOWN" }),
                StopsMerge::NotKnownYet,
            ),
            (
                json!({ "mergeStateStatus": "UNKNOWN" }),
                StopsMerge::NotKnownYet,
            ),
            (json!({ "mergeStateStatus": "BEHIND" }), StopsMerge::Behind),
            (json!({ "isMergeQueueEnabled": true }), StopsMerge::Queue),
            (
                blocked(json!({ "reviewDecision": "CHANGES_REQUESTED" })),
                StopsMerge::ChangesRequested,
            ),
            (
                blocked(json!({ "reviewDecision": "REVIEW_REQUIRED" })),
                StopsMerge::ReviewMissing,
            ),
            (
                blocked(json!({ "statusCheckRollup": { "state": "FAILURE" } })),
                StopsMerge::ChecksFailed,
            ),
            (
                blocked(json!({ "statusCheckRollup": { "state": "PENDING" } })),
                StopsMerge::ChecksRunning,
            ),
            (
                blocked(json!({ "reviewDecision": "APPROVED" })),
                StopsMerge::Rule,
            ),
            (
                blocked(json!({ "statusCheckRollup": null })),
                StopsMerge::Rule,
            ),
            // One that GitHub adds later.
            (json!({ "mergeStateStatus": "HELD_BACK" }), StopsMerge::Rule),
        ] {
            // Also for one who may merge past a rule.
            let found = read(answer("ADMIN", &changes)).expect("it is there");
            assert_eq!(
                found.stands,
                MergeStands::Stopped { by: expected },
                "{changes}"
            );
        }
    }

    #[test]
    fn whoever_may_not_write_there_may_not_merge() {
        for (permission, expected) in [
            ("ADMIN", ready(HeadChecksAre::Passed)),
            ("MAINTAIN", ready(HeadChecksAre::Passed)),
            ("WRITE", ready(HeadChecksAre::Passed)),
            (
                "TRIAGE",
                MergeStands::Stopped {
                    by: StopsMerge::NoRight,
                },
            ),
            (
                "READ",
                MergeStands::Stopped {
                    by: StopsMerge::NoRight,
                },
            ),
        ] {
            let found = read(answer(permission, &json!({}))).expect("it is there");
            assert_eq!(found.stands, expected, "{permission}");
        }
    }

    fn stands_with(changes: &Value) -> MergeStands {
        read(answer("WRITE", changes)).expect("it is there").stands
    }

    fn failed_are(names: &[&str], unnamed: u32) -> FailedChecks {
        let named = names.iter().map(|&it| it.to_owned()).collect();
        FailedChecks { named, unnamed }
    }

    #[test]
    fn the_checks_that_failed_are_named_and_not_one_that_ran_again_and_the_others_are_counted() {
        let run = |name: &str, suite: &str, event: &str, conclusion: &str, started_at: &str| {
            json!({
                "__typename": "CheckRun", "name": name, "status": "COMPLETED",
                "conclusion": conclusion, "detailsUrl": null, "startedAt": started_at,
                "checkSuite": { "id": suite, "app": { "slug": "github-actions" }, "workflowRun": {
                    "event": event, "workflow": { "name": "CI", "resourcePath": "/ci.yml" },
                } },
            })
        };
        let status = |context: &str, state: &str| {
            json!({
                "__typename": "StatusContext", "context": context, "state": state, "targetUrl": null,
            })
        };
        let nodes = json!([
            run("test", "one", "push", "FAILURE", "2026-01-01T00:00:00Z"),
            run(
                "test",
                "three",
                "pull_request",
                "FAILURE",
                "2026-01-01T00:00:00Z"
            ),
            run("lint", "one", "push", "FAILURE", "2026-01-01T00:00:00Z"),
            run("lint", "two", "push", "SUCCESS", "2026-01-01T01:00:00Z"),
            status("cla", "ERROR"),
            status("preview", "SUCCESS"),
            null,
        ]);
        let contexts = json!({
            "totalCount": 107,
            // Three of these were listed: one of them ran again. Two were not.
            "checkRunCountsByState": [
                { "state": "FAILURE", "count": 4 },
                { "state": "TIMED_OUT", "count": 1 },
                { "state": "SUCCESS", "count": 100 },
            ],
            "statusContextCountsByState": [
                { "state": "ERROR", "count": 1 },
                { "state": "SUCCESS", "count": 1 },
            ],
            "nodes": nodes,
        });
        let with = |state: &str| {
            let rollup = json!({ "state": state, "contexts": contexts });
            json!({ "mergeStateStatus": "UNSTABLE", "statusCheckRollup": rollup })
        };
        let failed = failed_are(&["CI / test (pull_request)", "CI / test (push)", "cla"], 2);

        let expected = ready(HeadChecksAre::Failed(failed.clone()));
        assert_eq!(stands_with(&with("FAILURE")), expected);
        let expected = ready(HeadChecksAre::Running(failed));
        assert_eq!(stands_with(&with("PENDING")), expected);
    }

    #[test]
    fn checks_that_no_rule_asks_for_are_passed_only_when_github_says_so() {
        let state = |state: &str| json!({ "state": state });
        for (status, rollup, expected) in [
            ("CLEAN", state("SUCCESS"), HeadChecksAre::Passed),
            ("CLEAN", Value::Null, HeadChecksAre::NoChecks),
            ("HAS_HOOKS", Value::Null, HeadChecksAre::NoChecks),
            (
                "UNSTABLE",
                state("FAILURE"),
                HeadChecksAre::Failed(failed_are(&[], 1)),
            ),
            (
                "UNSTABLE",
                state("PENDING"),
                HeadChecksAre::Running(failed_are(&[], 0)),
            ),
            ("UNSTABLE", state("SUCCESS"), HeadChecksAre::NotSaid),
            ("UNSTABLE", Value::Null, HeadChecksAre::NotSaid),
        ] {
            let changes = json!({ "mergeStateStatus": status, "statusCheckRollup": rollup });
            assert_eq!(stands_with(&changes), ready(expected), "{changes}");
        }

        let refused = GraphError {
            kind: Some("FORBIDDEN".into()),
            message: "Resource not accessible".into(),
            path: json!(["repository", "pullRequest", "statusCheckRollup"]),
        };
        let data = answer("WRITE", &json!({ "statusCheckRollup": null }));
        let data = serde_json::from_value(data).expect("the answer is read");
        let found = found(data, &[refused]).expect("the rest is there");
        let found = found.expect("it is there");
        assert_eq!(found.stands, ready(HeadChecksAre::NotSaid));
    }

    #[test]
    fn a_review_that_asks_for_changes_is_told_where_no_rule_needs_one() {
        let page = |more: bool, nodes: Value| {
            let more = json!({ "hasNextPage": more });
            json!({ "latestOpinionatedReviews": { "pageInfo": more, "nodes": nodes } })
        };
        let nodes = |nodes: Value| page(false, nodes);
        let against = json!({ "state": "CHANGES_REQUESTED" });
        let approved = json!({ "state": "APPROVED" });
        for (changes, reviews) in [
            (nodes(json!([approved])), ReviewsAre::NoneAgainst),
            (
                nodes(json!([approved, against])),
                ReviewsAre::ChangesRequested,
            ),
            (nodes(json!([null, against])), ReviewsAre::ChangesRequested),
            (nodes(json!([null])), ReviewsAre::NotSaid),
            (page(true, json!([approved])), ReviewsAre::NotSaid),
            (page(true, json!([against])), ReviewsAre::ChangesRequested),
            (
                json!({ "latestOpinionatedReviews": null }),
                ReviewsAre::NotSaid,
            ),
            (
                json!({ "reviewDecision": "CHANGES_REQUESTED" }),
                ReviewsAre::ChangesRequested,
            ),
        ] {
            let checks = HeadChecksAre::Passed;
            let expected = MergeStands::Ready { checks, reviews };
            assert_eq!(stands_with(&changes), expected, "{changes}");
        }
    }

    #[test]
    fn a_head_is_the_whole_name_of_a_commit() {
        let whole = "AB".repeat(20);
        let read = FullCommitId::new(whole).expect("a whole name");
        assert_eq!(read.as_str(), "ab".repeat(20));
        FullCommitId::new("1".repeat(64)).expect("one of SHA-256");
        for no_name in ["", "1111", "main", &"g".repeat(40), &"1".repeat(41)] {
            assert_eq!(FullCommitId::new(no_name), Err(FullCommitIdError));
        }
    }

    #[test]
    fn a_merge_names_the_one_head_and_the_method() {
        let merge = Merge {
            repository: widgets(),
            number: 12,
            head: FullCommitId::new(HEAD).expect("a whole name"),
            method: MergeMethod::Squash,
        };

        let (path, body) = request(&merge);

        assert_eq!(path, "/repos/acme/widgets/pulls/12/merge");
        assert_eq!(body, json!({ "sha": HEAD, "merge_method": "squash" }));
    }
}
