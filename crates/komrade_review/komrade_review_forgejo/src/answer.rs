//! What an answer of Forgejo means: its status, its headers and its body.

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_review::{FeedError, Timestamp};
use serde::Deserialize;
use serde::de::DeserializeOwned;

const OK: u16 = 200;
const UNAUTHORIZED: u16 = 401;
const FORBIDDEN: u16 = 403;
const NOT_FOUND: u16 = 404;
const TOO_MANY_REQUESTS: u16 = 429;
const UNAVAILABLE: u16 = 503;

/// An answer as it arrived, with the headers that are read.
pub(crate) struct Response {
    pub(crate) status: u16,
    /// `Retry-After`: the seconds to wait, or the date to wait until. A proxy before the Forgejo says it.
    pub(crate) retry_after: Option<String>,
    /// `X-Total-Count`: how many entries the list has over all of its pages.
    pub(crate) total: Option<String>,
    pub(crate) body: Vec<u8>,
}

/// What Forgejo said to one question.
pub(crate) enum Said<T> {
    Value {
        value: T,
        /// How many entries the whole list has, where it is a list and Forgejo says it.
        total: Option<usize>,
    },
    /// Nothing is there, or nothing that the token may know of.
    NotThere,
    /// It is there, and the token may not read it.
    NotAllowed,
}

impl<T> Said<T> {
    pub(crate) fn value(self) -> Option<T> {
        match self {
            Self::Value { value, .. } => Some(value),
            Self::NotThere | Self::NotAllowed => None,
        }
    }
}

/// Why nothing can be read, when it is the token that lacks a right.
pub(crate) fn not_allowed() -> FeedError {
    FeedError::Unreachable {
        reason:
            "the token may not read what komrade asks for: it needs `read:user`, `read:issue` and \
                 `read:repository`"
                .into(),
    }
}

impl Response {
    /// What it says at `now`. `wait_when_unsaid` is how long to wait when it asks to wait and names no time.
    ///
    /// The status alone decides: the text of an error may repeat what somebody wrote, so it goes nowhere.
    pub(crate) fn said<T: DeserializeOwned>(
        self,
        now: Timestamp,
        wait_when_unsaid: Duration,
    ) -> Result<Said<T>, FeedError> {
        let named = self.retry_after.as_deref().and_then(|it| until(it, now));
        match self.status {
            OK => {
                let value = serde_json::from_slice(&self.body);
                let value = value.map_err(|_| FeedError::Unreachable {
                    reason: "Forgejo did not answer with what was asked for".into(),
                })?;
                let total = self.total.and_then(|it| it.trim().parse().ok());
                Ok(Said::Value { value, total })
            }
            NOT_FOUND => Ok(Said::NotThere),
            FORBIDDEN => Ok(Said::NotAllowed),
            UNAUTHORIZED => Err(FeedError::NotSignedIn),
            TOO_MANY_REQUESTS => Err(FeedError::AskedToWait {
                until: named.unwrap_or_else(|| after(now, wait_when_unsaid)),
            }),
            status => Err(match named {
                Some(until) if status == UNAVAILABLE => FeedError::AskedToWait { until },
                _ => FeedError::Unreachable {
                    reason: format!("Forgejo answered with the status {status}"),
                },
            }),
        }
    }
}

/// The moment that a `Retry-After` names, a day from `now` at most.
fn until(retry_after: &str, now: Timestamp) -> Option<Timestamp> {
    let text = retry_after.trim();
    match text.parse() {
        Ok(seconds) => Some(after(now, Duration::from_secs(seconds))),
        Err(_) => DateTime::parse_from_rfc2822(text)
            .ok()
            .map(|date| date.with_timezone(&Utc).min(now + TimeDelta::days(1))),
    }
}

/// `wait` after `now`, or a day after it, when nobody would mean that long.
fn after(now: Timestamp, wait: Duration) -> Timestamp {
    let a_day = TimeDelta::days(1);
    now + TimeDelta::from_std(wait).unwrap_or(a_day).min(a_day)
}

#[derive(Deserialize)]
pub(crate) struct User {
    pub(crate) login: String,
}

impl User {
    /// The login of `user`, for an account that may be gone.
    pub(crate) fn login_of(user: Option<Self>) -> String {
        user.map_or_else(|| "Ghost".into(), |user| user.login)
    }
}

/// An issue, or a pull request as the lists of issues have it: without its branches.
#[derive(Deserialize)]
pub(crate) struct Issue {
    pub(crate) number: u64,
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) body: Option<String>,
    pub(crate) user: Option<User>,
    pub(crate) state: String,
    pub(crate) updated_at: Timestamp,
    #[serde(default)]
    pub(crate) repository: Option<RepositoryOfIssue>,
    /// There for a pull request alone.
    #[serde(default)]
    pub(crate) pull_request: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
pub(crate) struct RepositoryOfIssue {
    pub(crate) full_name: String,
}

#[derive(Deserialize)]
pub(crate) struct Pull {
    pub(crate) number: u64,
    pub(crate) title: String,
    pub(crate) user: Option<User>,
    /// `open` or `closed`, which a merged one is too.
    pub(crate) state: String,
    #[serde(default)]
    pub(crate) draft: bool,
    #[serde(default)]
    pub(crate) merged: bool,
    #[serde(default)]
    pub(crate) merged_at: Option<Timestamp>,
    pub(crate) updated_at: Timestamp,
    pub(crate) html_url: String,
    /// Who is asked for a review, and who approved it or asked for changes since.
    #[serde(default)]
    pub(crate) requested_reviewers: Option<Vec<Option<User>>>,
    #[serde(default)]
    pub(crate) requested_reviewers_teams: Option<Vec<Option<serde::de::IgnoredAny>>>,
    /// How it was opened: 0 from a branch, and 1 by a push to `refs/for`, which makes no branch.
    #[serde(default)]
    pub(crate) flow: i64,
    pub(crate) base: Side,
    pub(crate) head: Side,
}

/// The branch that a pull request comes from, or the one that it merges into.
#[derive(Deserialize)]
pub(crate) struct Side {
    /// The name of the branch, also once it is deleted. Of one that was pushed to `refs/for` it is empty in Forgejo 15,
    /// and a name such as `mila/topic` in 17, which is no branch.
    pub(crate) label: String,
    #[serde(rename = "ref")]
    pub(crate) git_ref: String,
    pub(crate) sha: String,
    pub(crate) repo_id: i64,
    /// `None` once the repository is deleted.
    pub(crate) repo: Option<RepositoryOfPull>,
}

#[derive(Deserialize)]
pub(crate) struct RepositoryOfPull {
    pub(crate) full_name: String,
    pub(crate) clone_url: String,
}

/// The newest status of each check of a commit.
#[derive(Deserialize)]
pub(crate) struct CombinedStatus {
    /// `None` when there is none.
    pub(crate) statuses: Option<Vec<Option<Status>>>,
}

#[derive(Deserialize)]
pub(crate) struct Status {
    /// Which check it is of.
    pub(crate) context: String,
    pub(crate) status: String,
}

#[derive(Deserialize)]
pub(crate) struct GitRef {
    #[serde(rename = "ref")]
    name: String,
    object: GitObject,
}

#[derive(Deserialize)]
struct GitObject {
    sha: String,
}

impl GitRef {
    /// The commit that the ref `name` is at, of `refs`: Forgejo answers with every one that begins like it.
    pub(crate) fn commit_of(name: &str, refs: Vec<Self>) -> Option<String> {
        let found = refs.into_iter().find(|git_ref| git_ref.name == name);
        found.map(|git_ref| git_ref.object.sha)
    }
}

/// A review of a pull request, or that one was asked for.
#[derive(Deserialize)]
pub(crate) struct Review {
    pub(crate) id: u64,
    pub(crate) state: String,
    /// `None` for a team.
    pub(crate) user: Option<User>,
}

/// One page of a list. Forgejo writes `null` for an entry that it could not put together, and for a list of none.
pub(crate) trait Page: DeserializeOwned {
    type Entry: Entry;

    fn into_entries(self) -> Vec<Option<Self::Entry>>;
}

impl<T: DeserializeOwned + Entry> Page for Option<Vec<Option<T>>> {
    type Entry = T;

    fn into_entries(self) -> Vec<Option<T>> {
        self.unwrap_or_default()
    }
}

impl Page for CombinedStatus {
    type Entry = Status;

    fn into_entries(self) -> Vec<Option<Status>> {
        self.statuses.unwrap_or_default()
    }
}

/// An entry of a list that is read page after page.
pub(crate) trait Entry {
    /// What tells it from every other one of its list.
    fn key(&self) -> String;
}

impl Entry for Issue {
    fn key(&self) -> String {
        let repository = self.repository.as_ref();
        let repository = repository.map_or("", |it| it.full_name.as_str());
        format!("{repository}#{}", self.number)
    }
}

impl Entry for Pull {
    fn key(&self) -> String {
        self.number.to_string()
    }
}

impl Entry for Status {
    fn key(&self) -> String {
        self.context.clone()
    }
}

impl Entry for Review {
    fn key(&self) -> String {
        self.id.to_string()
    }
}

/// The entries of a list that were read, without those that were `null`.
pub(crate) struct Listed<T> {
    pub(crate) entries: Vec<T>,
    pub(crate) are: Entries,
}

/// How much of a list its entries are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entries {
    All,
    /// As many as were asked for, and there may be more.
    Enough,
    /// Some are missing that Forgejo counts.
    NotAll,
    /// The same one stood on two pages: the list changed while it was read, so another one may have slipped by.
    Moved,
    /// It went on after the last page that is read of a list.
    WithoutEnd,
}

#[cfg(test)]
mod tests {
    use super::*;

    const A_MINUTE: Duration = Duration::from_secs(60);

    fn now() -> Timestamp {
        "2026-12-30T10:00:00Z".parse().unwrap()
    }

    fn error(status: u16, retry_after: Option<&str>) -> Option<FeedError> {
        let response = Response {
            status,
            retry_after: retry_after.map(str::to_owned),
            total: None,
            body: br#"{ "message": "the token t0ps3cret of tom" }"#.to_vec(),
        };
        response.said::<User>(now(), A_MINUTE).err()
    }

    fn wait(until: &str) -> Option<FeedError> {
        let until = until.parse().unwrap();
        Some(FeedError::AskedToWait { until })
    }

    #[test]
    fn a_forgejo_that_asks_to_wait_says_until_when_or_it_is_a_minute() {
        let date = Some("Wed, 30 Dec 2026 10:05:00 GMT");

        assert_eq!(error(429, Some("30")), wait("2026-12-30T10:00:30Z"));
        assert_eq!(error(429, date), wait("2026-12-30T10:05:00Z"));
        assert_eq!(error(429, None), wait("2026-12-30T10:01:00Z"));
        assert_eq!(error(503, Some("30")), wait("2026-12-30T10:00:30Z"));
        let for_ever = u64::MAX.to_string();
        assert_eq!(error(429, Some(&for_ever)), wait("2026-12-31T10:00:00Z"));
        let far = Some("Wed, 30 Dec 2099 10:00:00 GMT");
        assert_eq!(error(429, far), wait("2026-12-31T10:00:00Z"));
    }

    #[test]
    fn why_there_is_no_answer_says_the_status_and_nothing_of_the_body() {
        assert_eq!(error(401, None), Some(FeedError::NotSignedIn));
        for status in [200, 500, 502, 503] {
            let said = error(status, None).unwrap();
            assert!(matches!(said, FeedError::Unreachable { .. }), "{said}");
            assert!(!said.to_string().contains("t0ps3cret"), "{said}");
        }
        assert_eq!(error(403, None), None, "whoever asked decides on it");
        assert_eq!(error(404, None), None);
    }
}
