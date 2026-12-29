//! The question what has one number in some repositories, a pull request or an issue, and what its answer means.
//!
//! Each repository is one field of one query, under an alias.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::answer::Author;
use super::spent::RATE_LIMIT;
use super::{Item, ItemKind, ItemState, NumberIn, RepositoryName};

/// What is read of either kind.
const ITEM: &str = "fragment item on IssueOrPullRequest {
  __typename
  ... on Issue {
    title
    author {
      login
    }
    state
  }
  ... on PullRequest {
    title
    author {
      login
    }
    state
    isDraft
    headRefName
    baseRefName
    isCrossRepository
  }
}";

/// The question what has `number` in each of `repositories`.
pub(super) fn question(number: u64, repositories: &[RepositoryName]) -> Value {
    let mut parameters = String::new();
    let mut fields = String::new();
    let mut variables = Map::from_iter([("number".to_owned(), json!(number))]);
    for (at, repository) in repositories.iter().enumerate() {
        // Writing into a `String` does not fail.
        let _ = write!(parameters, ", $o{at}: String!, $n{at}: String!");
        let _ = writeln!(
            fields,
            "  {}: repository(owner: $o{at}, name: $n{at}) {{ \
             issueOrPullRequest(number: $number) {{ ...item }} }}",
            alias(at)
        );
        variables.insert(format!("o{at}"), json!(repository.owner));
        variables.insert(format!("n{at}"), json!(repository.name));
    }
    json!({
        "query": format!("query ($number: Int!{parameters}) {{\n  {RATE_LIMIT}\n{fields}}}\n{ITEM}"),
        "variables": variables,
    })
}

fn alias(at: usize) -> String {
    format!("repository{at}")
}

/// The data of an answer: each repository by its alias, and `null` for one that is not there, or that the login may not
/// read.
pub(super) type Data = BTreeMap<String, Option<InRepository>>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InRepository {
    issue_or_pull_request: Option<Node>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
pub(super) enum Node {
    Issue {
        title: String,
        author: Option<Author>,
        state: ItemState,
    },
    #[serde(rename_all = "camelCase")]
    PullRequest {
        title: String,
        author: Option<Author>,
        state: ItemState,
        is_draft: bool,
        head_ref_name: String,
        base_ref_name: String,
        is_cross_repository: bool,
    },
}

/// What `data` says of each of `repositories`.
pub(super) fn found(repositories: &[RepositoryName], mut data: Data) -> Vec<NumberIn> {
    let in_each = repositories.iter().enumerate().map(|(at, repository)| {
        let repository = repository.clone();
        match data.remove(&alias(at)).flatten() {
            None => NumberIn::NotReadable { repository },
            Some(InRepository {
                issue_or_pull_request: None,
            }) => NumberIn::Nothing { repository },
            Some(InRepository {
                issue_or_pull_request: Some(node),
            }) => NumberIn::Item {
                repository,
                item: item(node),
            },
        }
    });
    in_each.collect()
}

pub(super) fn item(node: Node) -> Item {
    match node {
        Node::Issue {
            title,
            author,
            state,
        } => Item {
            title,
            author: Author::login_of(author),
            state,
            kind: ItemKind::Issue,
        },
        Node::PullRequest {
            title,
            author,
            state,
            is_draft,
            head_ref_name,
            base_ref_name,
            is_cross_repository,
        } => Item {
            title,
            author: Author::login_of(author),
            state,
            kind: ItemKind::PullRequest {
                draft: is_draft,
                head: head_ref_name,
                base: base_ref_name,
                from_fork: is_cross_repository,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository(name: &str) -> RepositoryName {
        RepositoryName {
            owner: "acme".into(),
            name: name.into(),
        }
    }

    #[test]
    fn one_question_asks_every_repository_for_the_number() {
        let question = question(12, &[repository("widgets"), repository("gizmos")]);

        let query = question["query"].as_str().expect("a query");
        assert!(query.starts_with(
            "query ($number: Int!, $o0: String!, $n0: String!, $o1: String!, $n1: String!) {"
        ));
        assert_eq!(
            query.matches("issueOrPullRequest(number: $number)").count(),
            2
        );
        assert_eq!(
            question["variables"],
            json!({ "number": 12, "o0": "acme", "n0": "widgets", "o1": "acme", "n1": "gizmos" })
        );
    }

    #[test]
    fn an_answer_says_what_has_the_number_in_each_repository() {
        let repositories = ["widgets", "gizmos", "gadgets", "secrets"].map(repository);
        let data: Data = serde_json::from_value(json!({
            "repository0": { "issueOrPullRequest": {
                "__typename": "Issue", "title": "metrics are off", "author": { "login": "ada" }, "state": "OPEN",
            } },
            "repository1": { "issueOrPullRequest": {
                "__typename": "PullRequest", "title": "feat: metrics", "author": null, "state": "MERGED", "isDraft": false,
                "headRefName": "feat/metrics", "baseRefName": "main", "isCrossRepository": true,
            } },
            "repository2": { "issueOrPullRequest": null },
            "repository3": null,
        }))
        .expect("the answer is read");

        let [widgets, gizmos, gadgets, secrets] = repositories.clone();
        assert_eq!(
            found(&repositories, data),
            [
                NumberIn::Item {
                    repository: widgets,
                    item: Item {
                        title: "metrics are off".into(),
                        author: "ada".into(),
                        state: ItemState::Open,
                        kind: ItemKind::Issue,
                    },
                },
                NumberIn::Item {
                    repository: gizmos,
                    item: Item {
                        title: "feat: metrics".into(),
                        author: "ghost".into(),
                        state: ItemState::Merged,
                        kind: ItemKind::PullRequest {
                            draft: false,
                            head: "feat/metrics".into(),
                            base: "main".into(),
                            from_fork: true,
                        },
                    },
                },
                NumberIn::Nothing {
                    repository: gadgets
                },
                NumberIn::NotReadable {
                    repository: secrets
                },
            ]
        );
    }
}
