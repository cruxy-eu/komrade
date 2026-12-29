//! The question what the text of one pull request or issue is, and what its answer means.

use std::fmt;

use serde::Deserialize;
use serde_json::{Value, json};

use super::answer::GraphError;
use super::{AskError, RepositoryName};

const QUERY: &str = "query ($owner: String!, $name: String!, $number: Int!) {
  rateLimit { cost limit remaining resetAt }
  repository(owner: $owner, name: $name) {
    issueOrPullRequest(number: $number) {
      ... on Issue {
        body
      }
      ... on PullRequest {
        body
      }
    }
  }
}";

/// What a pull request or an issue says below its title, in Markdown, as it was written.
///
/// It may hold what is nobody's business, so its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct ItemText(pub String);

impl fmt::Debug for ItemText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ItemText({} bytes)", self.0.len())
    }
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
    issue_or_pull_request: Option<Node>,
}

#[derive(Deserialize)]
struct Node {
    body: ItemText,
}

/// The text in `data`, or `None` when nothing that the login may read has the number.
///
/// # Errors
///
/// `errors` say something else than that, as that the organization wants a sign-on first.
pub(super) fn found(data: Data, errors: &[GraphError]) -> Result<Option<ItemText>, AskError> {
    /// What GitHub calls the error of a repository or a number that is not there.
    const NOT_FOUND: &str = "NOT_FOUND";

    let node = data.repository.and_then(|it| it.issue_or_pull_request);
    if let Some(node) = node {
        return Ok(Some(node.body));
    }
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
    use super::*;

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
    fn an_answer_has_the_text_when_something_has_the_number() {
        let read = |data| {
            found(
                serde_json::from_value(data).expect("the answer is read"),
                &[],
            )
        };

        let text = json!({ "repository": { "issueOrPullRequest": { "body": "It stops.\r\n" } } });
        assert_eq!(read(text), Ok(Some(ItemText("It stops.\r\n".into()))));
        for nothing in [
            json!({ "repository": { "issueOrPullRequest": null } }),
            json!({ "repository": null }),
        ] {
            assert_eq!(read(nothing), Ok(None));
        }
    }

    /// What it means that GitHub names no repository, and says this error of `kind` with it.
    fn without_data(kind: Option<&str>, message: &str) -> Result<Option<ItemText>, AskError> {
        let error = GraphError {
            kind: kind.map(str::to_owned),
            message: message.into(),
            path: Value::Null,
        };
        found(Data { repository: None }, &[error])
    }

    #[test]
    fn a_number_that_is_not_there_is_no_error_and_a_refusal_says_why() {
        let gone = "Could not resolve to a Repository with the name 'acme/widgets'.";
        assert_eq!(without_data(Some("NOT_FOUND"), gone), Ok(None));

        let refused = |said: &str| {
            Err(AskError::Unreachable {
                reason: format!("GitHub refused the question: {said}"),
            })
        };
        let sign_on = "Resource protected by organization SAML enforcement.";
        assert_eq!(without_data(Some("FORBIDDEN"), sign_on), refused(sign_on));
        assert_eq!(without_data(None, "Something"), refused("Something"));
    }

    #[test]
    fn a_refusal_with_a_link_says_its_kind_alone() {
        let link = "Sign on at https://github.com/orgs/acme/sso?authorization_request=secret";

        for (kind, said) in [
            (Some("FORBIDDEN"), "FORBIDDEN"),
            (None, "it does not say why"),
        ] {
            let reason = format!("GitHub refused the question: {said}");
            let refused = Err(AskError::Unreachable { reason });
            assert_eq!(without_data(kind, link), refused);
        }
    }

    #[test]
    fn debug_does_not_repeat_the_text() {
        assert_eq!(
            format!("{:?}", ItemText("secret".into())),
            "ItemText(6 bytes)"
        );
    }
}
