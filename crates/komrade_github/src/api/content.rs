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
pub struct PullRequestContent {
    /// The commit GitHub has for its head, which the checks are of.
    pub head_commit: String,
    pub description: ItemText,
    pub checks: HeadChecks,
    pub timeline: Timeline,
}

/// The checks of the head of a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadChecks {
    /// None when it has no check at all.
    Known {
        /// In the order of GitHub, 100 at most.
        checks: Vec<Check>,
        /// How many it has besides.
        left_out: u32,
    },
    /// GitHub did not say them, as when the login may not read them.
    NotSaid,
}

/// One check of a commit: a check run, or a status of the older kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    /// The workflow of GitHub Actions that it is a job of.
    pub workflow: Option<String>,
    pub state: CheckState,
    /// Its page, when it has one.
    pub url: Option<String>,
}

/// What happened to a pull request, the oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    /// The newest ones, 100 at most.
    pub entries: Vec<TimelineEntry>,
    /// How many older ones there are.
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
struct Contexts {
    total_count: u32,
    /// One that the login may not read is `null`.
    nodes: Vec<Option<Context>>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
enum Context {
    CheckRun {
        name: String,
        status: String,
        /// `null` while it runs.
        conclusion: Option<String>,
        details_url: Option<String>,
        check_suite: Option<Suite>,
    },
    StatusContext {
        context: String,
        state: String,
        target_url: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Suite {
    /// `null` when GitHub Actions did not start it.
    workflow_run: Option<WorkflowRun>,
}

#[derive(Deserialize)]
struct WorkflowRun {
    workflow: Workflow,
}

#[derive(Deserialize)]
struct Workflow {
    name: String,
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
) -> Result<Option<PullRequestContent>, AskError> {
    let Some(node) = data.repository.and_then(|it| it.pull_request) else {
        return nothing_there(errors);
    };
    let checks_failed = errors.iter().any(|error| {
        let names = error.path.as_array();
        names.is_some_and(|names| names.iter().any(|name| name == "statusCheckRollup"))
    });
    let checks = match node.status_check_rollup {
        Some(Rollup { contexts }) => HeadChecks::Known {
            left_out: left_out(contexts.total_count, contexts.nodes.len()),
            checks: contexts.nodes.into_iter().flatten().map(check).collect(),
        },
        None if checks_failed => HeadChecks::NotSaid,
        None => HeadChecks::Known {
            checks: Vec::new(),
            left_out: 0,
        },
    };
    let items = node.timeline_items;
    Ok(Some(PullRequestContent {
        head_commit: node.head_ref_oid,
        description: node.body,
        checks,
        timeline: Timeline {
            left_out: left_out(items.filtered_count, items.nodes.len()),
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

fn check(context: Context) -> Check {
    match context {
        Context::CheckRun {
            name,
            status,
            conclusion,
            details_url,
            check_suite,
        } => Check {
            name,
            workflow: check_suite
                .and_then(|suite| suite.workflow_run)
                .map(|run| run.workflow.name),
            state: check_state(conclusion.as_deref().unwrap_or(&status)),
            url: details_url,
        },
        Context::StatusContext {
            context,
            state,
            target_url,
        } => Check {
            name: context,
            workflow: None,
            state: check_state(&state),
            url: target_url,
        },
    }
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

    fn read(data: Value) -> Result<Option<PullRequestContent>, AskError> {
        read_with(data, &[])
    }

    fn read_with(
        data: Value,
        errors: &[GraphError],
    ) -> Result<Option<PullRequestContent>, AskError> {
        let data = serde_json::from_value(data).expect("the answer is read");
        found(data, errors)
    }

    fn pull_request(rollup: Value, items: Value) -> Value {
        json!({ "repository": { "pullRequest": {
            "headRefOid": HEAD,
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
                "checkSuite": { "workflowRun": workflow },
            })
        };
        let status = json!({
            "__typename": "StatusContext", "context": "cla", "state": "ERROR", "targetUrl": null,
        });
        let ci = json!({ "workflow": { "name": "CI" } });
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
            workflow: workflow.map(str::to_owned),
            state,
            url: Some(format!("https://github.com/{name}")),
        };
        let content = content.expect("an answer").expect("a pull request");
        assert_eq!(content.head_commit, HEAD);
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
                left_out: 99,
            }
        );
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
                left_out: 124,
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
