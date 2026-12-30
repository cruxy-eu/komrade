//! The question what one pull request says in full, and what its answer means.

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

use super::answer::{CheckState, GraphError, check_state, nothing_there};
use super::{AskError, ItemText, RepositoryName};

/// GitHub hands out 100 of a list at most: the first checks, and the newest entries of the timeline.
const QUERY: &str = include_str!("content.graphql");

/// What one pull request says in full, as GitHub has it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WholePullRequest {
    /// The commit GitHub has for its head, which the checks are of.
    pub head_commit: String,
    /// The login that opened it. None when the account is gone.
    pub opened_by: Option<String>,
    pub opened_at: DateTime<Utc>,
    pub description: ItemText,
    pub checks: HeadChecks,
    pub timeline: Timeline,
}

/// The checks of the head of a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadChecks {
    /// None when it has no check at all.
    Known {
        /// In the order of GitHub, 100 at most. Of one that ran again in another check suite the last run counts alone.
        checks: Vec<Check>,
        /// How many it has besides: more than GitHub hands out at once, and those that the login may not read.
        left_out: u32,
    },
    /// GitHub did not say any, as when the login may not read them.
    NotSaid,
}

/// One check of a commit: a check run, or a status of the older kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    /// The app that it is of. None for a status of the older kind.
    pub app: Option<String>,
    /// The workflow of GitHub Actions that it is a job of.
    pub workflow: Option<WorkflowOf>,
    pub state: CheckState,
    /// Its page, when it has one.
    pub url: Option<String>,
}

/// The workflow of a check, with what tells it apart from another one of its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowOf {
    pub name: String,
    /// The path of its page, which ends in the name of its file.
    pub path: String,
    /// What started it: `push`, or `pull_request`.
    pub event: String,
}

/// What happened to a pull request, the oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    /// The newest ones, 100 at most.
    pub entries: Vec<TimelineEntry>,
    /// How many there are besides: older ones, and those that the login may not read.
    pub left_out: u32,
}

/// One thing that happened to a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineEntry {
    /// The login that did it, or for a commit without one the name of its author. None when the account is gone.
    pub by: Option<String>,
    /// For a commit, when it was made: GitHub does not say when it was pushed.
    pub at: DateTime<Utc>,
    pub what: Happened,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Happened {
    /// A commit that is in the pull request now.
    Commit {
        commit: String,
        title: ItemText,
    },
    /// Its branch was pushed again, over what it had.
    ForcePush {
        /// The head after it. None when GitHub has that no more.
        commit: Option<String>,
    },
    Comment {
        text: ItemText,
        url: String,
    },
    Review {
        verdict: Verdict,
        text: ItemText,
        /// How many comments on lines it has.
        comments: u32,
        url: String,
    },
    Merge {
        /// The commit that merged it.
        commit: Option<String>,
    },
}

/// What a review on GitHub says of a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Commented,
    Approved,
    RequestedChanges,
    /// It said something else before, and does not count any more.
    Dismissed,
}

pub(super) fn question(number: u64, repository: &RepositoryName) -> Value {
    json!({
        "query": QUERY,
        "variables": { "owner": repository.owner, "name": repository.name, "number": number },
    })
}

/// The data of an answer, with `null` for a repository that is not there, or that the login may not read.
#[derive(Deserialize)]
pub(super) struct Data {
    repository: Option<InRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InRepository {
    pull_request: Option<Node>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    head_ref_oid: String,
    author: Option<Account>,
    created_at: DateTime<Utc>,
    body: ItemText,
    /// `null` when its head has no check at all, and with an error next to the data when they are not said.
    status_check_rollup: Option<Rollup>,
    timeline_items: Items,
}

#[derive(Deserialize)]
struct Rollup {
    contexts: Contexts,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Contexts {
    total_count: u32,
    /// One that the login may not read is `null`.
    nodes: Vec<Option<CheckNode>>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
enum CheckNode {
    CheckRun {
        name: String,
        status: String,
        /// `null` while it runs.
        conclusion: Option<String>,
        details_url: Option<String>,
        /// `null` while it waits for its turn.
        started_at: Option<DateTime<Utc>>,
        check_suite: Option<Suite>,
    },
    StatusContext {
        context: String,
        state: String,
        target_url: Option<String>,
    },
    /// A kind that GitHub has since.
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Suite {
    id: String,
    app: Option<App>,
    /// `null` when GitHub Actions did not start it.
    workflow_run: Option<WorkflowRun>,
}

#[derive(Deserialize)]
struct App {
    slug: String,
}

#[derive(Deserialize)]
struct WorkflowRun {
    /// What started it: `push`, or `pull_request`.
    event: String,
    workflow: Workflow,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Workflow {
    name: String,
    /// The path of its page, which names its file: two files can give their workflows one name.
    resource_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Items {
    /// How many there are of the kinds that are asked for.
    filtered_count: u32,
    /// One that the login may not read is `null`.
    nodes: Vec<Option<Item>>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
enum Item {
    PullRequestCommit {
        commit: Commit,
    },
    HeadRefForcePushedEvent {
        actor: Option<Account>,
        created_at: DateTime<Utc>,
        after_commit: Option<CommitName>,
    },
    IssueComment {
        author: Option<Account>,
        created_at: DateTime<Utc>,
        body: ItemText,
        url: String,
    },
    PullRequestReview {
        author: Option<Account>,
        /// `null` while its author still writes it.
        submitted_at: Option<DateTime<Utc>>,
        state: String,
        body: ItemText,
        comments: Count,
        url: String,
    },
    MergedEvent {
        actor: Option<Account>,
        created_at: DateTime<Utc>,
        commit: Option<CommitName>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Commit {
    oid: String,
    message_headline: ItemText,
    committed_date: DateTime<Utc>,
    author: Option<Author>,
}

#[derive(Deserialize)]
struct Author {
    name: Option<String>,
    /// `null` when no account has its address.
    user: Option<Account>,
}

/// `null` in its place when the account is gone.
#[derive(Deserialize)]
struct Account {
    login: String,
}

#[derive(Deserialize)]
struct CommitName {
    oid: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Count {
    total_count: u32,
}

/// What `data` says of the pull request, or `None` when none that the login may read has the number.
///
/// # Errors
///
/// `errors` say something else than that, as that the organization wants a sign-on first.
pub(super) fn found(
    data: Data,
    errors: &[GraphError],
) -> Result<Option<WholePullRequest>, AskError> {
    let Some(node) = data.repository.and_then(|it| it.pull_request) else {
        return nothing_there(errors);
    };
    let not_said = errors.iter().any(|error| {
        let names = error.path.as_array();
        names.is_some_and(|names| names.iter().any(|name| name == "statusCheckRollup"))
    });
    let checks = match node.status_check_rollup {
        Some(Rollup { contexts }) => head_checks(contexts),
        None if not_said => HeadChecks::NotSaid,
        None => HeadChecks::Known {
            checks: Vec::new(),
            left_out: 0,
        },
    };
    let items = node.timeline_items;
    Ok(Some(WholePullRequest {
        head_commit: node.head_ref_oid,
        opened_by: node.author.map(|it| it.login),
        opened_at: node.created_at,
        description: node.body,
        checks,
        timeline: Timeline {
            left_out: left_out(items.filtered_count, items.nodes.iter().flatten().count()),
            entries: items
                .nodes
                .into_iter()
                .flatten()
                .filter_map(entry)
                .collect(),
        },
    }))
}

/// How many of `all` are not among the `listed` ones.
fn left_out(all: u32, listed: usize) -> u32 {
    all.saturating_sub(u32::try_from(listed).unwrap_or(u32::MAX))
}

/// The checks of `contexts` that can be read. When there are some and none can, GitHub did not say them.
fn head_checks(contexts: Contexts) -> HeadChecks {
    let total_count = contexts.total_count;
    let read = runs(contexts);
    if read.is_empty() && total_count > 0 {
        return HeadChecks::NotSaid;
    }
    HeadChecks::Known {
        left_out: left_out(total_count, read.len()),
        checks: last_runs(read),
    }
}

/// The checks of `contexts` that failed, without those that ran again, and how many failed runs were read for that.
pub(super) fn failed_checks(contexts: Contexts) -> (Vec<Check>, usize) {
    let has_failed = |check: &Check| check.state == CheckState::Failed;
    let read = runs(contexts);
    let failed = read.iter().filter(|it| has_failed(&it.check)).count();
    let checks = last_runs(read).into_iter().filter(has_failed);
    (checks.collect(), failed)
}

fn runs(contexts: Contexts) -> Vec<Run> {
    let nodes = contexts.nodes.into_iter().flatten();
    nodes.filter_map(run).collect()
}

/// One run of a check, with what tells the runs of one check apart from those of another.
struct Run {
    check: Check,
    /// The check suite that it is in. None for a status of the older kind, which GitHub names once.
    suite: Option<String>,
    started_at: Option<DateTime<Utc>>,
}

impl Run {
    fn is_of_the_check_of(&self, other: &Self) -> bool {
        (&self.check.name, &self.check.app, &self.check.workflow)
            == (&other.check.name, &other.check.app, &other.check.workflow)
    }
}

/// When the last of `runs` started. One that did not start yet is the newest.
fn last_start<'a>(runs: impl Iterator<Item = &'a Run>) -> (bool, Option<DateTime<Utc>>) {
    let starts = runs.map(|run| (run.started_at.is_none(), run.started_at));
    starts.max().unwrap_or_default()
}

/// The checks of `runs`, without those that ran again. A run that failed or was cancelled says nothing once a later check
/// suite has the same check.
///
/// Two of one name in one suite are two jobs, and both stay: a job that failed is never hidden by another one.
fn last_runs(runs: Vec<Run>) -> Vec<Check> {
    let ran_again: Vec<bool> = runs.iter().map(|run| ran_again(run, &runs)).collect();
    let last = runs.into_iter().zip(ran_again);
    last.filter(|(_, ran_again)| !ran_again)
        .map(|(run, _)| run.check)
        .collect()
}

/// Whether a later check suite than the one of `run` has its check.
///
/// A job that is run again in its own suite needs nothing here: GitHub then names its last run alone.
fn ran_again(run: &Run, runs: &[Run]) -> bool {
    let of_its_check = |it: &&Run| it.suite.is_some() && it.is_of_the_check_of(run);
    let same = || runs.iter().filter(of_its_check);
    let here = last_start(same().filter(|it| it.suite == run.suite));
    run.suite.is_some() && last_start(same().filter(|it| it.suite != run.suite)) > here
}

/// None for a kind that is not known.
fn run(node: CheckNode) -> Option<Run> {
    Some(match node {
        CheckNode::CheckRun {
            name,
            status,
            conclusion,
            details_url,
            started_at,
            check_suite,
        } => {
            let (suite, app, workflow_run) = match check_suite {
                Some(suite) => (Some(suite.id), suite.app, suite.workflow_run),
                None => (None, None, None),
            };
            let workflow = workflow_run.map(|it| WorkflowOf {
                name: it.workflow.name,
                path: it.workflow.resource_path,
                event: it.event,
            });
            Run {
                check: Check {
                    name,
                    app: app.map(|app| app.slug),
                    workflow,
                    state: check_state(conclusion.as_deref().unwrap_or(&status)),
                    url: details_url,
                },
                suite,
                started_at,
            }
        }
        CheckNode::StatusContext {
            context,
            state,
            target_url,
        } => Run {
            check: Check {
                name: context,
                app: None,
                workflow: None,
                state: check_state(&state),
                url: target_url,
            },
            suite: None,
            started_at: None,
        },
        CheckNode::Unknown => return None,
    })
}

/// None for a review that its author did not send yet, which GitHub shows to them alone.
fn entry(item: Item) -> Option<TimelineEntry> {
    let login = |account: Option<Account>| account.map(|it| it.login);
    let oid = |commit: Option<CommitName>| commit.map(|it| it.oid);
    let (by, at, what) = match item {
        Item::PullRequestCommit { commit } => {
            let by = commit.author.and_then(|it| login(it.user).or(it.name));
            let what = Happened::Commit {
                commit: commit.oid,
                title: commit.message_headline,
            };
            (by, commit.committed_date, what)
        }
        Item::HeadRefForcePushedEvent {
            actor,
            created_at,
            after_commit,
        } => {
            let commit = oid(after_commit);
            (login(actor), created_at, Happened::ForcePush { commit })
        }
        Item::IssueComment {
            author,
            created_at,
            body: text,
            url,
        } => (login(author), created_at, Happened::Comment { text, url }),
        Item::PullRequestReview {
            author,
            submitted_at,
            state,
            body,
            comments,
            url,
        } => {
            let what = Happened::Review {
                verdict: match state.as_str() {
                    "APPROVED" => Verdict::Approved,
                    "CHANGES_REQUESTED" => Verdict::RequestedChanges,
                    "DISMISSED" => Verdict::Dismissed,
                    "PENDING" => return None,
                    // One that GitHub adds later says something, and decides nothing here.
                    _ => Verdict::Commented,
                },
                text: body,
                comments: comments.total_count,
                url,
            };
            (login(author), submitted_at?, what)
        }
        Item::MergedEvent {
            actor,
            created_at,
            commit,
        } => {
            let commit = oid(commit);
            (login(actor), created_at, Happened::Merge { commit })
        }
    };
    Some(TimelineEntry { by, at, what })
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    const HEAD: &str = "1111111111111111111111111111111111111111";

    fn read(data: Value) -> Result<Option<WholePullRequest>, AskError> {
        read_with(data, &[])
    }

    fn read_with(data: Value, errors: &[GraphError]) -> Result<Option<WholePullRequest>, AskError> {
        let data = serde_json::from_value(data).expect("the answer is read");
        found(data, errors)
    }

    fn pull_request(rollup: Value, items: Value) -> Value {
        json!({ "repository": { "pullRequest": {
            "headRefOid": HEAD,
            "author": { "login": "tom" },
            "createdAt": "2026-12-29T09:05:00Z",
            "body": "It **stops**.",
            "statusCheckRollup": rollup,
            "timelineItems": items,
        } } })
    }

    fn no_items() -> Value {
        json!({ "filteredCount": 0, "nodes": [] })
    }

    fn at(minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 29, 9, minute, 0).unwrap()
    }

    fn text(text: &str) -> ItemText {
        ItemText(text.into())
    }

    #[test]
    fn a_question_names_one_number_of_one_repository() {
        let widgets = RepositoryName {
            owner: "acme".into(),
            name: "widgets".into(),
        };

        assert_eq!(
            question(12, &widgets)["variables"],
            json!({ "owner": "acme", "name": "widgets", "number": 12 })
        );
    }

    #[test]
    fn each_check_has_its_name_its_state_and_its_page() {
        let run = |name: &str, status: &str, conclusion: Value, workflow: Value| {
            json!({
                "__typename": "CheckRun", "name": name, "status": status, "conclusion": conclusion,
                "detailsUrl": format!("https://github.com/{name}"),
                "checkSuite": { "id": "one", "workflowRun": workflow },
            })
        };
        let status = json!({
            "__typename": "StatusContext", "context": "cla", "state": "ERROR", "targetUrl": null,
        });
        let ci = json!({
            "event": "push", "workflow": { "name": "CI", "resourcePath": "/actions/workflows/ci.yml" },
        });
        let rollup = json!({ "contexts": { "totalCount": 104, "nodes": [
            run("lint", "COMPLETED", json!("SUCCESS"), ci.clone()),
            run("test", "COMPLETED", json!("TIMED_OUT"), ci.clone()),
            null,
            run("docs", "IN_PROGRESS", Value::Null, Value::Null),
            status,
        ] } });

        let content = read(pull_request(rollup, no_items()));

        let check = |name: &str, workflow: Option<&str>, state| Check {
            name: name.into(),
            app: None,
            workflow: workflow.map(|name| WorkflowOf {
                name: name.into(),
                path: "/actions/workflows/ci.yml".into(),
                event: "push".into(),
            }),
            state,
            url: Some(format!("https://github.com/{name}")),
        };
        let content = content.expect("an answer").expect("a pull request");
        assert_eq!(content.head_commit, HEAD);
        assert_eq!(content.opened_by.as_deref(), Some("tom"));
        assert_eq!(content.opened_at, at(5));
        assert_eq!(content.description, text("It **stops**."));
        assert_eq!(
            content.checks,
            HeadChecks::Known {
                checks: vec![
                    check("lint", Some("CI"), CheckState::Passed),
                    check("test", Some("CI"), CheckState::Failed),
                    check("docs", None, CheckState::Running),
                    Check {
                        url: None,
                        ..check("cla", None, CheckState::Failed)
                    },
                ],
                left_out: 100,
            }
        );
    }

    /// The checks that `nodes` say, of `count` in all.
    fn checks_of(count: u32, nodes: &[Value]) -> HeadChecks {
        let rollup = json!({ "contexts": { "totalCount": count, "nodes": nodes } });
        let content = read(pull_request(rollup, no_items()));
        content.expect("an answer").expect("a pull request").checks
    }

    #[test]
    fn checks_that_may_not_be_read_are_never_no_checks() {
        let kind_of_later = json!({ "__typename": "Deployment", "name": "preview" });

        assert_eq!(
            checks_of(2, &[Value::Null, Value::Null]),
            HeadChecks::NotSaid
        );
        assert_eq!(
            checks_of(1, std::slice::from_ref(&kind_of_later)),
            HeadChecks::NotSaid
        );
        let some = [
            Value::Null,
            json!({ "__typename": "StatusContext", "context": "cla", "state": "SUCCESS", "targetUrl": null }),
            kind_of_later,
        ];
        let HeadChecks::Known { checks, left_out } = checks_of(3, &some) else {
            panic!("one can be read");
        };
        assert_eq!((checks.len(), left_out), (1, 2));
        let none = HeadChecks::Known {
            checks: vec![],
            left_out: 0,
        };
        assert_eq!(checks_of(0, &[]), none);
    }

    /// A run of the job `test`, in the suite `suite`, of the workflow `CI` in the file `file`.
    fn run_of(suite: &str, file: &str, conclusion: &str, started_at: Option<&str>) -> Value {
        json!({
            "__typename": "CheckRun", "name": "test", "status": "COMPLETED",
            "conclusion": conclusion, "detailsUrl": null, "startedAt": started_at,
            "checkSuite": { "id": suite, "app": { "slug": "github-actions" }, "workflowRun": {
                "event": "push", "workflow": { "name": "CI", "resourcePath": file },
            } },
        })
    }

    /// The states of the checks of `nodes`, in their order.
    fn states(nodes: &[Value]) -> Vec<CheckState> {
        let count = u32::try_from(nodes.len()).expect("a few");
        let HeadChecks::Known { checks, left_out } = checks_of(count, nodes) else {
            panic!("they can be read");
        };
        assert_eq!(left_out, 0, "an older run is not left out");
        checks.iter().map(|it| it.state).collect()
    }

    const NINE: Option<&str> = Some("2026-12-29T09:00:00Z");
    const TEN: Option<&str> = Some("2026-12-29T10:00:00Z");
    const CI: &str = "/acme/widgets/actions/workflows/ci.yml";

    #[test]
    fn of_a_check_that_ran_again_in_another_suite_the_last_run_counts() {
        let cancelled = run_of("one", CI, "CANCELLED", NINE);
        let passed = run_of("two", CI, "SUCCESS", TEN);
        let both_ways = [
            [cancelled.clone(), passed.clone()],
            [passed.clone(), cancelled],
        ];
        for nodes in both_ways {
            assert_eq!(states(&nodes), [CheckState::Passed]);
        }
        let waits = run_of("three", CI, "FAILURE", None);
        assert_eq!(states(&[waits, passed]), [CheckState::Failed]);
    }

    #[test]
    fn a_check_that_failed_is_never_hidden_by_another_one_of_its_name() {
        let both = [CheckState::Failed, CheckState::Passed];
        let failed = run_of("one", CI, "FAILURE", NINE);

        // Two jobs of one workflow, and two files that call their workflow the same.
        let another_job = run_of("one", CI, "SUCCESS", TEN);
        assert_eq!(states(&[failed.clone(), another_job.clone()]), both);
        let file = "/acme/widgets/actions/workflows/nightly.yml";
        let another_file = run_of("two", file, "SUCCESS", TEN);
        assert_eq!(states(&[failed.clone(), another_file]), both);

        // Another event started it, and another app has it.
        let mut of_the_label = run_of("two", CI, "SUCCESS", TEN);
        of_the_label["checkSuite"]["workflowRun"]["event"] = json!("pull_request");
        assert_eq!(states(&[failed.clone(), of_the_label]), both);
        let mut of_another_app = run_of("two", CI, "SUCCESS", TEN);
        of_another_app["checkSuite"]["app"]["slug"] = json!("another");
        assert_eq!(states(&[failed.clone(), of_another_app]), both);

        // Both jobs ran again, and one of them failed again.
        let again = [
            failed,
            another_job,
            run_of("two", CI, "SUCCESS", TEN),
            run_of("two", CI, "FAILURE", Some("2026-12-29T10:01:00Z")),
        ];
        assert_eq!(states(&again), [CheckState::Passed, CheckState::Failed]);
    }

    #[test]
    fn a_head_without_checks_is_told_apart_from_checks_that_github_does_not_say() {
        let checks = |errors: &[GraphError]| {
            let answer = read_with(pull_request(Value::Null, no_items()), errors);
            answer.expect("an answer").expect("a pull request").checks
        };
        let error = |path| GraphError {
            kind: Some("FORBIDDEN".into()),
            message: "Resource not accessible".into(),
            path,
        };

        let none = HeadChecks::Known {
            checks: vec![],
            left_out: 0,
        };
        assert_eq!(checks(&[]), none);
        let elsewhere = error(json!(["repository", "pullRequest", "timelineItems"]));
        assert_eq!(checks(&[elsewhere]), none);
        let refused = error(json!(["repository", "pullRequest", "statusCheckRollup"]));
        assert_eq!(checks(&[refused]), HeadChecks::NotSaid);
    }

    #[test]
    fn the_timeline_says_who_did_what_and_when() {
        let items = json!({ "filteredCount": 130, "nodes": [
            { "__typename": "PullRequestCommit", "commit": {
                "oid": "aaaa", "messageHeadline": "Stop it", "committedDate": "2026-12-29T09:01:00Z",
                "author": { "name": "Tom", "user": { "login": "tom" } } } },
            { "__typename": "PullRequestCommit", "commit": {
                "oid": "bbbb", "messageHeadline": "Again", "committedDate": "2026-12-29T09:02:00Z",
                "author": { "name": "An Agent", "user": null } } },
            { "__typename": "HeadRefForcePushedEvent", "actor": { "login": "tom" },
              "createdAt": "2026-12-29T09:03:00Z", "afterCommit": null },
            { "__typename": "IssueComment", "author": null, "body": "Why?",
              "createdAt": "2026-12-29T09:04:00Z", "url": "https://github.com/c" },
            null,
            { "__typename": "MergedEvent", "actor": { "login": "tom" },
              "createdAt": "2026-12-29T09:05:00Z", "commit": { "oid": "cccc" } },
        ] });

        let content = read(pull_request(Value::Null, items));

        let entry = |by: Option<&str>, minute, what| TimelineEntry {
            by: by.map(str::to_owned),
            at: at(minute),
            what,
        };
        let commit = |commit: &str, title: &str| Happened::Commit {
            commit: commit.into(),
            title: text(title),
        };
        let comment = Happened::Comment {
            text: text("Why?"),
            url: "https://github.com/c".into(),
        };
        let merge = Happened::Merge {
            commit: Some("cccc".into()),
        };
        assert_eq!(
            content
                .expect("an answer")
                .expect("a pull request")
                .timeline,
            Timeline {
                entries: vec![
                    entry(Some("tom"), 1, commit("aaaa", "Stop it")),
                    entry(Some("An Agent"), 2, commit("bbbb", "Again")),
                    entry(Some("tom"), 3, Happened::ForcePush { commit: None }),
                    entry(None, 4, comment),
                    entry(Some("tom"), 5, merge),
                ],
                left_out: 125,
            }
        );
    }

    #[test]
    fn a_review_has_its_verdict_and_one_that_was_not_sent_is_left_out() {
        let verdict = |state: &str| {
            let submitted = match state {
                "PENDING" => Value::Null,
                _ => json!("2026-12-29T09:01:00Z"),
            };
            let items = json!({ "filteredCount": 1, "nodes": [{
                "__typename": "PullRequestReview", "author": { "login": "ann" }, "body": "",
                "state": state, "submittedAt": submitted, "comments": { "totalCount": 3 },
                "url": "https://github.com/r",
            }] });
            let content = read(pull_request(Value::Null, items));
            let timeline = content.expect("an answer").expect("one").timeline;
            assert_eq!(timeline.left_out, 0);
            let entry = timeline.entries.into_iter().next()?;
            let Happened::Review {
                verdict, comments, ..
            } = entry.what
            else {
                panic!("a review");
            };
            assert_eq!(comments, 3);
            Some(verdict)
        };

        assert_eq!(verdict("APPROVED"), Some(Verdict::Approved));
        assert_eq!(
            verdict("CHANGES_REQUESTED"),
            Some(Verdict::RequestedChanges)
        );
        assert_eq!(verdict("COMMENTED"), Some(Verdict::Commented));
        assert_eq!(verdict("DISMISSED"), Some(Verdict::Dismissed));
        assert_eq!(verdict("PENDING"), None);
    }

    #[test]
    fn a_number_that_no_pull_request_has_is_no_error_and_a_refusal_is_one() {
        let nothing = json!({ "repository": { "pullRequest": null } });
        let error = |kind: &str| GraphError {
            kind: Some(kind.into()),
            message: "It says why.".into(),
            path: Value::Null,
        };

        assert_eq!(read_with(nothing.clone(), &[error("NOT_FOUND")]), Ok(None));
        assert_eq!(read(json!({ "repository": null })), Ok(None));
        let reason = "GitHub refused the question: It says why.".to_owned();
        assert_eq!(
            read_with(nothing, &[error("FORBIDDEN")]),
            Err(AskError::Unreachable { reason })
        );
    }

    #[test]
    fn debug_repeats_nothing_that_somebody_wrote() {
        let items = json!({ "filteredCount": 2, "nodes": [
            { "__typename": "PullRequestCommit", "commit": {
                "oid": "aaaa", "messageHeadline": "secret", "committedDate": "2026-12-29T09:01:00Z",
                "author": null } },
            { "__typename": "IssueComment", "author": null, "body": "secret",
              "createdAt": "2026-12-29T09:04:00Z", "url": "https://github.com/c" },
        ] });
        let mut answer = pull_request(Value::Null, items);
        answer["repository"]["pullRequest"]["body"] = json!("secret");

        assert!(!format!("{:?}", read(answer)).contains("secret"));
    }
}
