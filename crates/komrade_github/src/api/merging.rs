//! Whether a pull request can be merged, how, and the merge itself: the one thing that komrade writes on GitHub.
//!
//! GitHub also has a newer call, `merge-async`. For a pull request of a stack it merges every open one below it too, at
//! heads that nobody named, so it is not used.

use serde::Deserialize;
use serde_json::{Value, json};

use super::answer::{CheckState, GraphError, check_state, nothing_there};
use super::{Answer, AskError, RepositoryName};

const QUERY: &str = "query ($owner: String!, $name: String!, $number: Int!) {
  rateLimit { cost limit remaining resetAt }
  repository(owner: $owner, name: $name) {
    viewerPermission
    viewerDefaultMergeMethod
    pullRequest(number: $number) {
      state
      isDraft
      headRefOid
      mergeable
      mergeStateStatus
      isMergeQueueEnabled
      reviewDecision
      statusCheckRollup { state }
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

    /// Merges it, when its head is still the one that `merge` names. It is sent once, and never again by itself.
    fn merge(&self, merge: &Merge) -> impl Future<Output = Result<(), MergeError>> + Send;
}

/// A merge of one pull request at one head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merge {
    pub repository: RepositoryName,
    pub number: u64,
    /// The commit that its head has to be at.
    pub head: String,
    pub method: MergeMethod,
}

/// What GitHub says of a pull request that somebody wants to merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mergeable {
    /// The commit that its head is at.
    pub head: String,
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

/// Whether a pull request can be merged, and what stands in the way first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeStands {
    /// Nothing does.
    Ready {
        checks: HeadChecksAre,
    },
    /// It was merged or closed.
    NotOpen,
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

/// How the checks of a head stand that can be merged: no rule asks for the ones that did not pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadChecksAre {
    /// Or it has none.
    Passed,
    Failed,
    Running,
}

/// Why nothing was merged, or why that is not known.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MergeError {
    /// GitHub was not asked, or did not take the question.
    #[error("{error}")]
    NotAsked { error: AskError },
    #[error("the login may not merge there")]
    NoRight,
    #[error("GitHub has no such pull request that the login can read")]
    NotThere,
    #[error("the head of the pull request is another commit now")]
    AnotherHead,
    /// The reason is GitHub's own.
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
    let body = json!({ "sha": merge.head, "merge_method": merge.method.name() });
    (path, body)
}

#[derive(Deserialize)]
pub(super) struct Data {
    repository: Option<InRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InRepository {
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
    state: String,
    is_draft: bool,
    head_ref_oid: String,
    mergeable: Conflicts,
    merge_state_status: Status,
    is_merge_queue_enabled: bool,
    review_decision: Option<Decision>,
    /// `null` when its head has no check at all.
    status_check_rollup: Option<Rollup>,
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
struct Rollup {
    state: String,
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
    let Some(node) = repository.pull_request else {
        return nothing_there(errors);
    };
    Ok(Some(Mergeable {
        stands: stands(&node, repository.viewer_permission.as_ref()),
        head: node.head_ref_oid,
        method: repository.viewer_default_merge_method,
    }))
}

/// What stands in the way first. GitHub lets an administrator merge what a rule blocks, by the same call, so what is
/// blocked has to be known before.
fn stands(node: &Node, permission: Option<&Permission>) -> MergeStands {
    const OPEN: &str = "OPEN";

    if node.state != OPEN {
        return MergeStands::NotOpen;
    }
    match permission {
        Some(Permission::Admin | Permission::Maintain | Permission::Write) => {}
        Some(Permission::Less) | None => return MergeStands::NoRight,
    }
    if node.is_draft {
        return MergeStands::Draft;
    }
    match node.mergeable {
        Conflicts::Conflicting => return MergeStands::Conflicts,
        Conflicts::Unknown => return MergeStands::NotKnownYet,
        Conflicts::Mergeable => {}
    }
    if node.is_merge_queue_enabled {
        return MergeStands::Queue;
    }
    match node.merge_state_status {
        Status::Clean | Status::HasHooks | Status::Unstable => MergeStands::Ready {
            checks: match checks_of(node) {
                Some(CheckState::Failed) => HeadChecksAre::Failed,
                Some(CheckState::Running) => HeadChecksAre::Running,
                Some(CheckState::Passed) | None => HeadChecksAre::Passed,
            },
        },
        Status::Dirty => MergeStands::Conflicts,
        Status::Behind => MergeStands::Behind,
        Status::Draft => MergeStands::Draft,
        Status::Unknown => MergeStands::NotKnownYet,
        Status::Blocked => blocked(node),
    }
}

fn checks_of(node: &Node) -> Option<CheckState> {
    let checks = node.status_check_rollup.as_ref()?;
    Some(check_state(&checks.state))
}

fn blocked(node: &Node) -> MergeStands {
    match node.review_decision {
        Some(Decision::ChangesRequested) => return MergeStands::ChangesRequested,
        Some(Decision::ReviewRequired) => return MergeStands::ReviewMissing,
        Some(Decision::Approved) | None => {}
    }
    match checks_of(node) {
        Some(CheckState::Failed) => MergeStands::ChecksFailed,
        Some(CheckState::Running) => MergeStands::ChecksRunning,
        Some(CheckState::Passed) | None => MergeStands::Rule,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: MergeStands = MergeStands::Ready {
        checks: HeadChecksAre::Passed,
    };
    const HEAD: &str = "1111111111111111111111111111111111111111";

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
            "mergeable": "MERGEABLE",
            "mergeStateStatus": "CLEAN",
            "isMergeQueueEnabled": false,
            "reviewDecision": null,
            "statusCheckRollup": { "state": "SUCCESS" },
        });
        for (name, value) in changes.as_object().expect("an object") {
            pull_request[name] = value.clone();
        }
        json!({ "repository": {
            "viewerPermission": permission,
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
            head: HEAD.into(),
            method: MergeMethod::Squash,
            stands: READY,
        };
        assert_eq!(read(answer("WRITE", &json!({}))), Some(expected));
        for nothing in [
            json!({ "repository": null }),
            json!({ "repository": {
                "viewerPermission": "READ", "viewerDefaultMergeMethod": "MERGE", "pullRequest": null,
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
            (json!({ "state": "MERGED" }), MergeStands::NotOpen),
            (json!({ "state": "CLOSED" }), MergeStands::NotOpen),
            (json!({ "isDraft": true }), MergeStands::Draft),
            (
                json!({ "mergeable": "CONFLICTING" }),
                MergeStands::Conflicts,
            ),
            (
                json!({ "mergeStateStatus": "DIRTY" }),
                MergeStands::Conflicts,
            ),
            (
                json!({ "mergeable": "UNKNOWN", "mergeStateStatus": "UNKNOWN" }),
                MergeStands::NotKnownYet,
            ),
            (
                json!({ "mergeStateStatus": "UNKNOWN" }),
                MergeStands::NotKnownYet,
            ),
            (json!({ "mergeStateStatus": "BEHIND" }), MergeStands::Behind),
            (json!({ "isMergeQueueEnabled": true }), MergeStands::Queue),
            // A check that no rule asks for.
            (
                json!({ "mergeStateStatus": "UNSTABLE", "statusCheckRollup": { "state": "FAILURE" } }),
                MergeStands::Ready {
                    checks: HeadChecksAre::Failed,
                },
            ),
            (
                json!({ "mergeStateStatus": "HAS_HOOKS", "statusCheckRollup": null }),
                READY,
            ),
            (
                blocked(json!({ "reviewDecision": "CHANGES_REQUESTED" })),
                MergeStands::ChangesRequested,
            ),
            (
                blocked(json!({ "reviewDecision": "REVIEW_REQUIRED" })),
                MergeStands::ReviewMissing,
            ),
            (
                blocked(json!({ "statusCheckRollup": { "state": "FAILURE" } })),
                MergeStands::ChecksFailed,
            ),
            (
                blocked(json!({ "statusCheckRollup": { "state": "PENDING" } })),
                MergeStands::ChecksRunning,
            ),
            (
                blocked(json!({ "reviewDecision": "APPROVED" })),
                MergeStands::Rule,
            ),
            (
                blocked(json!({ "statusCheckRollup": null })),
                MergeStands::Rule,
            ),
            // One that GitHub adds later.
            (
                json!({ "mergeStateStatus": "HELD_BACK" }),
                MergeStands::Rule,
            ),
        ] {
            // Also for one who may merge past a rule.
            let found = read(answer("ADMIN", &changes)).expect("it is there");
            assert_eq!(found.stands, expected, "{changes}");
        }
    }

    #[test]
    fn whoever_may_not_write_there_may_not_merge() {
        for (permission, expected) in [
            ("ADMIN", READY),
            ("MAINTAIN", READY),
            ("WRITE", READY),
            ("TRIAGE", MergeStands::NoRight),
            ("READ", MergeStands::NoRight),
        ] {
            let found = read(answer(permission, &json!({}))).expect("it is there");
            assert_eq!(found.stands, expected, "{permission}");
        }
    }

    #[test]
    fn a_merge_names_the_one_head_and_the_method() {
        let (path, body) = request(&Merge {
            repository: widgets(),
            number: 12,
            head: HEAD.into(),
            method: MergeMethod::Squash,
        });

        assert_eq!(path, "/repos/acme/widgets/pulls/12/merge");
        assert_eq!(body, json!({ "sha": HEAD, "merge_method": "squash" }));
    }
}
