//! The question which pull requests of some branches were merged, and what its answer means.
//!
//! Each branch is one field of one query, under an alias, so many branches are one request.

use std::collections::BTreeMap;
use std::fmt::Write;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::spent::RATE_LIMIT;
use super::{HeadBranch, MergedBranch, MergedPullRequest, UnmergedPullRequest};

/// The question for `branches`: a query with one field for each, and the variables that name them.
pub(super) fn question(branches: &[HeadBranch]) -> Value {
    let mut parameters = String::new();
    let mut fields = String::new();
    let mut variables = Map::new();
    for (at, branch) in branches.iter().enumerate() {
        // Writing into a `String` does not fail.
        let _ = write!(
            parameters,
            "$o{at}: String!, $n{at}: String!, $b{at}: String!, "
        );
        let _ = writeln!(
            fields,
            "  {}: repository(owner: $o{at}, name: $n{at}) {{ \
             pullRequests(headRefName: $b{at}, {NEWEST}) {{ ...merged }} \
             open: pullRequests(headRefName: $b{at}, {OPEN}) {{ ...other }} \
             closed: pullRequests(headRefName: $b{at}, {CLOSED}) {{ ...other }} }}",
            alias(at)
        );
        variables.insert(format!("o{at}"), json!(branch.repository.owner));
        variables.insert(format!("n{at}"), json!(branch.repository.name));
        variables.insert(format!("b{at}"), json!(branch.branch));
    }
    json!({
        "query": format!("query ({parameters}) {{\n  {RATE_LIMIT}\n{fields}}}\n{MERGED}\n{OTHER}"),
        "variables": variables,
    })
}

fn alias(at: usize) -> String {
    format!("branch{at}")
}

/// Which pull requests of a branch are read: a name such as `develop` can have had any number of them.
const NEWEST: &str = "states: MERGED, first: 10, orderBy: { field: UPDATED_AT, direction: DESC }";

/// Which others of a branch are read, to know whether one of them says more of the branch than a merged one.
/// Several, because those of a fork count for less.
const OPEN: &str = "states: OPEN, first: 10";
const CLOSED: &str = "states: CLOSED, first: 10, orderBy: { field: CREATED_AT, direction: DESC }";

/// What is read of each pull request.
const MERGED: &str = "fragment merged on PullRequestConnection {
  nodes {
    number
    state
    headRefOid
    isCrossRepository
    mergedAt
    title
    baseRefName
    url
  }
}";

/// What is read of each one that was not merged.
const OTHER: &str = "fragment other on PullRequestConnection {
  nodes {
    number
    isCrossRepository
    isDraft
    title
    baseRefName
    url
  }
}";

/// The data of an answer: each branch by its alias, and `null` for one of a repository that is not there, or that the
/// login may not read.
pub(super) type Data = BTreeMap<String, Option<Repository>>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Repository {
    pull_requests: Nodes<Node>,
    open: Nodes<Other>,
    closed: Nodes<Other>,
}

#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Option<Vec<Option<T>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Other {
    number: u64,
    is_cross_repository: bool,
    is_draft: bool,
    title: String,
    base_ref_name: String,
    url: String,
}

impl From<Other> for UnmergedPullRequest {
    fn from(other: Other) -> Self {
        Self {
            number: other.number,
            draft: other.is_draft,
            title: other.title,
            base: other.base_ref_name,
            url: other.url,
        }
    }
}

/// Of the open and the closed ones of a branch, those that are of the repository itself. Those of a fork count when
/// there is none, nor one that `was_merged`: a pull request of a fork that I checked out is of a branch of that name.
fn unmerged(
    open: Nodes<Other>,
    closed: Nodes<Other>,
    was_merged: bool,
) -> Option<[Vec<UnmergedPullRequest>; 2]> {
    let of_a_fork = |other: &Other| other.is_cross_repository;
    let [open, closed] = [open, closed].map(|others| {
        let others = others.nodes?.into_iter().flatten();
        Some(others.partition::<Vec<_>, _>(of_a_fork))
    });
    let ((open_of_forks, open), (closed_of_forks, closed)) = (open?, closed?);
    let counted = if was_merged || !open.is_empty() || !closed.is_empty() {
        [open, closed]
    } else {
        [open_of_forks, closed_of_forks]
    };
    Some(counted.map(|others| others.into_iter().map(UnmergedPullRequest::from).collect()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    number: u64,
    state: String,
    head_ref_oid: String,
    is_cross_repository: bool,
    merged_at: Option<DateTime<Utc>>,
    title: String,
    base_ref_name: String,
    url: String,
}

/// What `data` says of each of `branches` that it answers.
///
/// A pull request from a fork has its branch in another repository, one of the same name. A merged one is left out, and
/// so is any other when the branch has one of its own.
pub(super) fn merged(branches: &[HeadBranch], mut data: Data) -> Vec<MergedBranch> {
    const MERGED: &str = "MERGED";

    branches
        .iter()
        .enumerate()
        .filter_map(|(at, branch)| {
            let found = data.remove(&alias(at))??;
            let pull_requests: Vec<_> = found
                .pull_requests
                .nodes?
                .into_iter()
                .flatten()
                .filter(|node| node.state == MERGED && !node.is_cross_repository)
                .filter_map(|node| {
                    Some(MergedPullRequest {
                        number: node.number,
                        head_commit: node.head_ref_oid,
                        merged_at: node.merged_at?,
                        title: node.title,
                        base: node.base_ref_name,
                        url: node.url,
                    })
                })
                .collect();
            let [open, closed] = unmerged(found.open, found.closed, !pull_requests.is_empty())?;
            Some(MergedBranch {
                branch: branch.clone(),
                pull_requests,
                open,
                closed,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::super::RepositoryName;
    use super::super::answer::Response;
    use super::*;

    fn branch(name: &str) -> HeadBranch {
        HeadBranch {
            repository: RepositoryName {
                owner: "acme".into(),
                name: "widgets".into(),
            },
            branch: name.into(),
        }
    }

    #[test]
    fn each_branch_is_a_field_of_one_query_and_is_named_in_the_variables_alone() {
        let question = question(&[branch("feature/one"), branch("feature/two")]);
        let query = question["query"].as_str().unwrap();

        assert!(query.contains("branch0: repository(owner: $o0, name: $n0)"));
        assert!(query.contains("pullRequests(headRefName: $b1, states: MERGED, first: 10"));
        assert!(query.contains("open: pullRequests(headRefName: $b1, states: OPEN"));
        assert!(query.contains("closed: pullRequests(headRefName: $b1, states: CLOSED"));
        assert!(!query.contains("feature"));
        assert_eq!(query.matches('{').count(), query.matches('}').count());
        assert_eq!(
            question["variables"],
            json!({
                "o0": "acme", "n0": "widgets", "b0": "feature/one",
                "o1": "acme", "n1": "widgets", "b1": "feature/two",
            })
        );
    }

    #[test]
    fn a_branch_has_what_was_merged_from_it_and_one_that_cannot_be_read_has_no_answer() {
        let node = |number: u64, state: &str, from_fork: bool| {
            json!({
                "number": number,
                "state": state,
                "headRefOid": "1".repeat(40),
                "isCrossRepository": from_fork,
                "mergedAt": "2026-11-30T09:00:00Z",
                "title": "add login",
                "baseRefName": "main",
                "url": "https://example.com/acme/widgets/pull/7",
            })
        };
        let other = |number: u64, from_fork: bool| {
            json!({
                "number": number,
                "isCrossRepository": from_fork,
                "isDraft": number == 8,
                "title": "try another login",
                "baseRefName": "main",
                "url": format!("https://example.com/acme/widgets/pull/{number}"),
            })
        };
        let read = |number: u64, draft: bool| UnmergedPullRequest {
            number,
            draft,
            title: "try another login".into(),
            base: "main".into(),
            url: format!("https://example.com/acme/widgets/pull/{number}"),
        };
        let body = json!({
            "data": {
                "rateLimit": { "cost": 1, "limit": 5000, "remaining": 4942, "resetAt": "2026-11-30T09:51:53Z" },
                "branch0": { "pullRequests": { "nodes": [
                    node(7, "MERGED", false), node(6, "MERGED", true), node(5, "CLOSED", false), null,
                ] }, "open": { "nodes": [other(9, true), other(8, false)] }, "closed": { "nodes": [
                    other(5, false), null,
                ] } },
                "branch1": null,
                "branch2": { "pullRequests": { "nodes": [] },
                    "open": { "nodes": [other(9, true)] }, "closed": { "nodes": [other(4, true)] } },
            },
            "errors": [{
                "type": "NOT_FOUND",
                "message": "Could not resolve to a Repository with the name 'acme/widgets'.",
            }],
        });
        let answer = Response {
            status: 200,
            body: body.to_string().into_bytes(),
            ..Response::default()
        };
        let said = answer
            .said::<Data>(Utc::now(), std::time::Duration::from_secs(60))
            .found
            .expect("one repository that is not there does not fail the others");
        assert_eq!(said.errors.len(), 1);

        let found = merged(&[branch("one"), branch("gone"), branch("two")], said.data);

        assert_eq!(
            found,
            [
                MergedBranch {
                    branch: branch("one"),
                    pull_requests: vec![MergedPullRequest {
                        number: 7,
                        head_commit: "1".repeat(40),
                        merged_at: Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap(),
                        title: "add login".into(),
                        base: "main".into(),
                        url: "https://example.com/acme/widgets/pull/7".into(),
                    }],
                    open: vec![read(8, true)],
                    closed: vec![read(5, false)],
                },
                MergedBranch {
                    branch: branch("two"),
                    pull_requests: Vec::new(),
                    open: vec![read(9, false)],
                    closed: vec![read(4, false)],
                },
            ]
        );
    }
}
