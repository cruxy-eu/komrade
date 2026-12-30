//! Whether a pull request can be merged, how, and the merge itself: the one thing that komrade writes on GitHub.
//!
//! GitHub also has a newer call, `merge-async`. For a pull request of a stack it merges every open one below it too, at
//! heads that nobody named, so it is not used.

use std::collections::BTreeSet;
use std::fmt;

use serde::Deserialize;
use serde_json::{Value, json};

use super::answer::{CheckState, GraphError, check_state, nothing_there};
use super::content::{self, Contexts, HeadChecks};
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
    /// read has it.
    fn mergeable(
        &self,
        number: u64,
        repository: &RepositoryName,
    ) -> impl Future<Output = Answer<Option<Mergeable>>> + Send;

    /// Merges it, when it is still as `merge` says that somebody saw it.
    ///
    /// GitHub takes a merge past a rule from an administrator, by the same call and without a word. So it is asked
    /// again right before, and the merge is sent only when nothing stands in the way then, once, and never again by
    /// itself. GitHub compares the head once more as it merges. It takes no base, so a pull request that is moved to
    /// another one in the moment between is merged there.
    ///
    /// Two merges of one pull request that overlap may have the second refused while the first goes through. So one that
    /// was refused, or got no answer, is followed by the question whether it is merged by now.
    fn merge(&self, merge: &Merge) -> impl Future<Output = Result<(), MergeError>> + Send;
}

/// A merge of one pull request, as somebody saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merge {
    pub repository: RepositoryName,
    pub number: u64,
    /// The commit that its head has to be at.
    pub head: FullCommitId,
    /// The branch that it has to merge into.
    pub base: String,
    pub method: MergeMethod,
    /// How its checks were. One that came to something else since stops the merge, unless they passed.
    pub checks: HeadChecksAre,
    /// How its reviews were. One against it that came since stops the merge.
    pub reviews: ReviewsAre,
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
    /// The names of those that failed, each after its workflow: `CI / test`. Of the first 100 that the head has: GitHub
    /// hands out no more at once, and says of the rest only that one failed.
    Failed {
        checks: BTreeSet<String>,
    },
    Running,
    /// GitHub left them out, or says that some did not pass and not which.
    NotSaid,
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
    /// It was merged before, with its head at this commit.
    #[error("the pull request was merged already")]
    MergedAlready { head: String },
    #[error("the head of the pull request is another commit now")]
    AnotherHead,
    #[error("the pull request merges into `{now}` now")]
    AnotherBase { now: String },
    #[error("{by}")]
    Stopped { by: StopsMerge },
    #[error("the checks of the pull request are not as they were seen")]
    OtherChecks { now: HeadChecksAre },
    #[error("the reviews of the pull request are not as they were seen")]
    OtherReviews { now: ReviewsAre },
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

/// Whether `merge` may be sent, by what GitHub just said of its pull request.
pub(super) fn may_be_sent(merge: &Merge, found: Mergeable) -> Result<(), MergeError> {
    match &found.stands {
        // What is over says so, whatever it is at now.
        MergeStands::Merged => Err(MergeError::MergedAlready { head: found.head }),
        MergeStands::Stopped {
            by: by @ StopsMerge::Closed,
        } => Err(MergeError::Stopped { by: *by }),
        MergeStands::Stopped { by } => {
            is_where_it_was(merge, &found)?;
            Err(MergeError::Stopped { by: *by })
        }
        MergeStands::Ready { checks, reviews } => {
            is_where_it_was(merge, &found)?;
            is_known(merge, checks, *reviews)
        }
    }
}

/// Whether the pull request has the head, the base and the repository that `merge` names.
fn is_where_it_was(merge: &Merge, found: &Mergeable) -> Result<(), MergeError> {
    if !found
        .repository
        .eq_ignore_ascii_case(&merge.repository.to_string())
    {
        return Err(MergeError::Refused {
            reason: format!("the repository is called `{}` now", found.repository),
        });
    }
    if found.head != merge.head.as_str() {
        return Err(MergeError::AnotherHead);
    }
    if found.base != merge.base {
        let now = found.base.clone();
        return Err(MergeError::AnotherBase { now });
    }
    Ok(())
}

/// Whether nothing speaks against it that whoever merges did not see. No rule asks for any of it, so nobody else says so.
fn is_known(merge: &Merge, checks: &HeadChecksAre, reviews: ReviewsAre) -> Result<(), MergeError> {
    let came_up = match checks {
        HeadChecksAre::Passed => false,
        HeadChecksAre::Failed { checks } => match &merge.checks {
            HeadChecksAre::Failed { checks: seen } => !checks.is_subset(seen),
            HeadChecksAre::NoChecks
            | HeadChecksAre::Passed
            | HeadChecksAre::Running
            | HeadChecksAre::NotSaid => true,
        },
        HeadChecksAre::NoChecks | HeadChecksAre::Running | HeadChecksAre::NotSaid => {
            *checks != merge.checks
        }
    };
    if came_up {
        let now = checks.clone();
        return Err(MergeError::OtherChecks { now });
    }
    if reviews != merge.reviews && reviews != ReviewsAre::NoneAgainst {
        return Err(MergeError::OtherReviews { now: reviews });
    }
    Ok(())
}

/// Whether what came of a merge leaves open that the pull request is merged by now, by this merge or by another one.
pub(super) fn may_be_merged(error: &MergeError) -> bool {
    match error {
        MergeError::AnotherHead | MergeError::Refused { .. } | MergeError::NotKnown { .. } => true,
        MergeError::NotAsked { .. }
        | MergeError::NotThere
        | MergeError::MergedAlready { .. }
        | MergeError::AnotherBase { .. }
        | MergeError::Stopped { .. }
        | MergeError::OtherChecks { .. }
        | MergeError::OtherReviews { .. } => false,
    }
}

/// What came of `merge`, which ended with `error`, by what GitHub says of its pull request after it. One that is still
/// open proves nothing: GitHub may be at it.
pub(super) fn looked_at_again(
    merge: &Merge,
    error: MergeError,
    found: Option<Mergeable>,
) -> Result<(), MergeError> {
    let Some(found) = found else {
        return Err(error);
    };
    match found.stands {
        MergeStands::Ready { .. } | MergeStands::Stopped { .. } => Err(error),
        MergeStands::Merged => {
            let is_what_was_sent = found.head == merge.head.as_str() && found.base == merge.base;
            match error {
                MergeError::NotKnown { .. } if is_what_was_sent => Ok(()),
                _ => Err(MergeError::MergedAlready { head: found.head }),
            }
        }
    }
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
        Some(CheckState::Failed) => HeadChecksAre::Failed {
            checks: failed(node),
        },
        Some(CheckState::Running) => HeadChecksAre::Running,
        Some(CheckState::Passed) | None if is_unstable => HeadChecksAre::NotSaid,
        Some(CheckState::Passed) => HeadChecksAre::Passed,
        None => match left_out {
            LeftOut::Nothing => HeadChecksAre::NoChecks,
            LeftOut::Something => HeadChecksAre::NotSaid,
        },
    }
}

/// The checks of the head that failed, as far as GitHub names them.
fn failed(node: &mut Node) -> BTreeSet<String> {
    let checks = node.status_check_rollup.as_mut();
    let contexts = checks.and_then(|it| it.contexts.take());
    let Some(HeadChecks::Known { checks, .. }) = contexts.map(content::head_checks) else {
        return BTreeSet::new();
    };
    let failed = checks
        .into_iter()
        .filter(|it| it.state == CheckState::Failed);
    let named = failed.map(|it| match it.workflow {
        Some(workflow) => format!("{} / {}", workflow.name, it.name),
        None => it.name,
    });
    named.collect()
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

    fn failed_are(names: &[&str]) -> HeadChecksAre {
        let checks = names.iter().map(|&it| it.to_owned()).collect();
        HeadChecksAre::Failed { checks }
    }

    #[test]
    fn the_checks_that_failed_are_named_after_their_workflow_and_not_one_that_ran_again() {
        let run = |name: &str, suite: &str, conclusion: &str, started_at: &str| {
            json!({
                "__typename": "CheckRun", "name": name, "status": "COMPLETED",
                "conclusion": conclusion, "detailsUrl": null, "startedAt": started_at,
                "checkSuite": { "id": suite, "app": { "slug": "github-actions" }, "workflowRun": {
                    "event": "push", "workflow": { "name": "CI", "resourcePath": "/ci.yml" },
                } },
            })
        };
        let status = |context: &str, state: &str| {
            json!({
                "__typename": "StatusContext", "context": context, "state": state, "targetUrl": null,
            })
        };
        let nodes = json!([
            run("test", "one", "FAILURE", "2026-01-01T00:00:00Z"),
            run("lint", "one", "FAILURE", "2026-01-01T00:00:00Z"),
            run("lint", "two", "SUCCESS", "2026-01-01T01:00:00Z"),
            status("cla", "ERROR"),
            status("preview", "SUCCESS"),
            null,
        ]);
        let contexts = json!({ "totalCount": 6, "nodes": nodes });
        let rollup = json!({ "state": "FAILURE", "contexts": contexts });
        let changes = json!({ "mergeStateStatus": "UNSTABLE", "statusCheckRollup": rollup });

        assert_eq!(
            stands_with(&changes),
            ready(failed_are(&["CI / test", "cla"]))
        );
    }

    #[test]
    fn checks_that_no_rule_asks_for_are_passed_only_when_github_says_so() {
        let state = |state: &str| json!({ "state": state });
        for (status, rollup, expected) in [
            ("CLEAN", state("SUCCESS"), HeadChecksAre::Passed),
            ("CLEAN", Value::Null, HeadChecksAre::NoChecks),
            ("HAS_HOOKS", Value::Null, HeadChecksAre::NoChecks),
            ("UNSTABLE", state("FAILURE"), failed_are(&[])),
            ("UNSTABLE", state("PENDING"), HeadChecksAre::Running),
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

    fn merge() -> Merge {
        Merge {
            repository: widgets(),
            number: 12,
            head: FullCommitId::new(HEAD).expect("a whole name"),
            base: "main".into(),
            method: MergeMethod::Squash,
            checks: HeadChecksAre::Passed,
            reviews: ReviewsAre::NoneAgainst,
        }
    }

    #[test]
    fn a_merge_may_be_sent_when_nothing_changed_and_nothing_stands_in_the_way() {
        let blocked = json!({ "mergeStateStatus": "BLOCKED", "reviewDecision": "REVIEW_REQUIRED" });
        let review_missing = StopsMerge::ReviewMissing;
        for (changes, expected) in [
            (json!({}), Ok(())),
            (
                json!({ "headRefOid": "2222" }),
                Err(MergeError::AnotherHead),
            ),
            (
                json!({ "baseRefName": "release" }),
                Err(MergeError::AnotherBase {
                    now: "release".into(),
                }),
            ),
            (blocked, Err(MergeError::Stopped { by: review_missing })),
            (
                json!({ "state": "MERGED", "headRefOid": "2222" }),
                Err(MergeError::MergedAlready {
                    head: "2222".into(),
                }),
            ),
            (
                json!({ "state": "CLOSED", "headRefOid": "2222" }),
                Err(MergeError::Stopped {
                    by: StopsMerge::Closed,
                }),
            ),
        ] {
            let found = read(answer("ADMIN", &changes)).expect("it is there");
            assert_eq!(may_be_sent(&merge(), found), expected, "{changes}");
        }
    }

    fn is_ready(checks: HeadChecksAre, reviews: ReviewsAre) -> Mergeable {
        Mergeable {
            stands: MergeStands::Ready { checks, reviews },
            ..read(answer("WRITE", &json!({}))).expect("it is there")
        }
    }

    #[test]
    fn what_came_up_against_it_after_it_was_seen_stops_a_merge_and_what_was_seen_does_not() {
        use HeadChecksAre as Checks;
        use ReviewsAre as Reviews;

        let none = Reviews::NoneAgainst;
        for (saw, now, stops) in [
            (Checks::Passed, failed_are(&["lint"]), true),
            (Checks::Passed, failed_are(&[]), true),
            (Checks::Running, failed_are(&["lint"]), true),
            (
                failed_are(&["lint"]),
                failed_are(&["CI / test", "lint"]),
                true,
            ),
            (
                failed_are(&["CI / test", "lint"]),
                failed_are(&["lint"]),
                false,
            ),
            (Checks::Passed, Checks::Running, true),
            (Checks::NoChecks, Checks::NotSaid, true),
            (failed_are(&["lint"]), failed_are(&["lint"]), false),
            (Checks::Running, Checks::Passed, false),
        ] {
            let merge = Merge {
                checks: saw,
                ..merge()
            };
            let expected = match stops {
                true => Err(MergeError::OtherChecks { now: now.clone() }),
                false => Ok(()),
            };
            assert_eq!(may_be_sent(&merge, is_ready(now, none)), expected);
        }
        for (saw, now, stops) in [
            (none, Reviews::ChangesRequested, true),
            (none, Reviews::NotSaid, true),
            (Reviews::ChangesRequested, Reviews::ChangesRequested, false),
            (Reviews::ChangesRequested, none, false),
        ] {
            let merge = Merge {
                reviews: saw,
                ..merge()
            };
            let expected = match stops {
                true => Err(MergeError::OtherReviews { now }),
                false => Ok(()),
            };
            assert_eq!(may_be_sent(&merge, is_ready(Checks::Passed, now)), expected);
        }
    }

    #[test]
    fn a_repository_that_was_renamed_is_refused_with_its_new_name() {
        let named = |repository: &str| Mergeable {
            repository: repository.into(),
            ..is_ready(HeadChecksAre::Passed, ReviewsAre::NoneAgainst)
        };
        let refused = MergeError::Refused {
            reason: "the repository is called `acme/gadgets` now".into(),
        };
        assert_eq!(may_be_sent(&merge(), named("acme/gadgets")), Err(refused));
        assert_eq!(may_be_sent(&merge(), named("Acme/Widgets")), Ok(()));
    }

    #[test]
    fn a_merge_that_was_refused_or_not_answered_is_told_as_merged_when_it_is_by_now() {
        let refused = || MergeError::Refused {
            reason: "it said so".into(),
        };
        let not_known = || MergeError::NotKnown {
            reason: "it said nothing".into(),
        };
        let merged = |head: &str, base: &str| Mergeable {
            head: head.into(),
            base: base.into(),
            stands: MergeStands::Merged,
            ..is_ready(HeadChecksAre::Passed, ReviewsAre::NoneAgainst)
        };
        let already = |head: &str| Err(MergeError::MergedAlready { head: head.into() });
        let open = || is_ready(HeadChecksAre::Passed, ReviewsAre::NoneAgainst);
        for (error, found, expected) in [
            (not_known(), Some(merged(HEAD, "main")), Ok(())),
            (not_known(), Some(merged("2222", "main")), already("2222")),
            (not_known(), Some(merged(HEAD, "release")), already(HEAD)),
            (not_known(), Some(open()), Err(not_known())),
            (not_known(), None, Err(not_known())),
            (refused(), Some(merged(HEAD, "main")), already(HEAD)),
            (refused(), Some(open()), Err(refused())),
        ] {
            assert_eq!(looked_at_again(&merge(), error, found), expected);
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
        let (path, body) = request(&merge());

        assert_eq!(path, "/repos/acme/widgets/pulls/12/merge");
        assert_eq!(body, json!({ "sha": HEAD, "merge_method": "squash" }));
    }
}
