//! The question which open pull requests and issues of some repositories have some words in their titles, and what its
//! answer means.
//!
//! It is one search over all the repositories, so it is one request however many there are.

use serde::Deserialize;
use serde_json::{Value, json};

use super::items::{Node, item};
use super::{RepositoryName, Titled, TitlesPage};

/// `ISSUE` finds pull requests too.
const QUERY: &str = "query ($search: String!, $first: Int!) {
  search(type: ISSUE, query: $search, first: $first) {
    pageInfo {
      hasNextPage
    }
    nodes {
      __typename
      ... on Issue {
        number
        repository {
          owner {
            login
          }
          name
        }
        title
        author {
          login
        }
        state
      }
      ... on PullRequest {
        number
        repository {
          owner {
            login
          }
          name
        }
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
    }
  }
}";

/// More than anybody reads below a field, so that some are left when others are listed already.
const FIRST: u32 = 20;

/// GitHub refuses a search of more text than this, qualifiers left out.
const LONGEST: usize = 256;

/// The question which open titles in `repositories` have every one of `words`. `None` when nothing can be searched
/// for: no word has a letter or a digit, or they are more than a title and than GitHub takes.
pub(super) fn question(words: &[String], repositories: &[RepositoryName]) -> Option<Value> {
    // In quotes a word is no qualifier and no operator, and GitHub documents no way to have a quote in one.
    let words: Vec<String> = words
        .iter()
        .map(|word| word.replace(['"', '\\'], " "))
        .flat_map(|word| {
            let parts = word.split_whitespace().map(str::to_owned);
            parts.collect::<Vec<_>>()
        })
        .filter(|word| word.contains(char::is_alphanumeric))
        .map(|word| format!("\"{word}\""))
        .collect();
    let words = words.join(" ");
    if words.is_empty() || words.chars().count() > LONGEST || repositories.is_empty() {
        return None;
    }
    let within: Vec<String> = repositories.iter().map(|it| format!("repo:{it}")).collect();
    let search = format!(
        "{words} in:title is:open {} sort:updated-desc",
        within.join(" ")
    );
    Some(json!({ "query": QUERY, "variables": { "search": search, "first": FIRST } }))
}

#[derive(Deserialize)]
pub(super) struct Data {
    search: Page,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    page_info: PageInfo,
    nodes: Vec<Option<Found>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
}

#[derive(Deserialize)]
struct Found {
    number: u64,
    repository: InRepository,
    #[serde(flatten)]
    node: Node,
}

#[derive(Deserialize)]
struct InRepository {
    owner: Owner,
    name: String,
}

#[derive(Deserialize)]
struct Owner {
    login: String,
}

/// What `data` says of `repositories`, each named as it was asked about: GitHub may write its name in another case.
pub(super) fn found(repositories: &[RepositoryName], data: Data) -> TitlesPage {
    let asked = |of: &InRepository| {
        repositories.iter().find(|it| {
            it.owner.eq_ignore_ascii_case(&of.owner.login) && it.name.eq_ignore_ascii_case(&of.name)
        })
    };
    let titled = data.search.nodes.into_iter().flatten().filter_map(|found| {
        Some(Titled {
            repository: asked(&found.repository)?.clone(),
            number: found.number,
            item: item(found.node),
        })
    });
    TitlesPage {
        titled: titled.collect(),
        has_more: data.search.page_info.has_next_page,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Item, ItemKind, ItemState};

    fn repository(name: &str) -> RepositoryName {
        RepositoryName {
            owner: "acme".into(),
            name: name.into(),
        }
    }

    fn search(words: &[&str]) -> Option<String> {
        let words: Vec<String> = words.iter().map(|it| (*it).to_owned()).collect();
        let question = question(&words, &[repository("widgets"), repository("gizmos")])?;
        question["variables"]["search"].as_str().map(str::to_owned)
    }

    #[test]
    fn one_question_searches_every_repository_and_takes_each_word_as_text() {
        let within = "in:title is:open repo:acme/widgets repo:acme/gizmos sort:updated-desc";

        assert_eq!(
            search(&["restore", "is:closed", "OR", "-"]),
            Some(format!(r#""restore" "is:closed" "OR" {within}"#))
        );
        assert_eq!(
            search(&[r#"a"b\c"#]),
            Some(format!(r#""a" "b" "c" {within}"#))
        );
    }

    #[test]
    fn nothing_is_asked_for_no_word_or_for_more_than_github_takes() {
        assert_eq!(search(&["-", "\""]), None);
        assert_eq!(search(&["word"; 50]), None);
    }

    #[test]
    fn an_answer_names_what_has_the_words_in_the_repositories_that_were_asked_about() {
        let data: Data = serde_json::from_value(json!({ "search": {
            "pageInfo": { "hasNextPage": true },
            "nodes": [
                {
                    "__typename": "Issue", "number": 12,
                    "repository": { "owner": { "login": "Acme" }, "name": "widgets" },
                    "title": "metrics are off", "author": { "login": "ada" }, "state": "OPEN",
                },
                null,
                {
                    "__typename": "PullRequest", "number": 13,
                    "repository": { "owner": { "login": "acme" }, "name": "gears" },
                    "title": "feat: metrics", "author": null, "state": "OPEN", "isDraft": true,
                    "headRefName": "feat/metrics", "baseRefName": "main", "isCrossRepository": false,
                },
            ],
        } }))
        .expect("the answer is read");

        let item = Item {
            title: "metrics are off".into(),
            author: "ada".into(),
            state: ItemState::Open,
            kind: ItemKind::Issue,
        };
        let titled = vec![Titled {
            repository: repository("widgets"),
            number: 12,
            item,
        }];
        assert_eq!(
            found(&[repository("widgets")], data),
            TitlesPage {
                titled,
                has_more: true
            }
        );
    }
}
