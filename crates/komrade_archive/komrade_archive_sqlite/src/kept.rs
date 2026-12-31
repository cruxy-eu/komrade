//! What the database keeps of each root, as documents of its own, and how a root is written as one and read back.
//!
//! A root is kept whole, as one JSON document, so saving one is one statement and nothing ever holds half a root.
//! The documents are this crate's own types: a change inside review changes what is kept only where this module
//! says so. A document that an earlier build wrote reads as long as it has every field of today's.

use chrono::{DateTime, Utc};
use exn::{Result, ResultExt};
use komrade_kernel::Repository;
use komrade_review::{
    BranchName, ChangeId, CheckCounts, Checks, CommitId, Concern, FeedError, FetchSource,
    ForgeHost, ForgeStack, KnownMerges, KnownPullRequests, MergedBranch, MergedDetails,
    MergedPullRequest, PullRequestNumber, PullRequestSummary, SourceStatus, Unmerged,
    UnmergedState,
};
use serde::{Deserialize, Serialize};

/// What is kept under the host of a forge is no root that this build reads, or a root could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what is kept of the forge of `{host}` is not what this build keeps of a forge")]
pub(crate) struct KeptRootError {
    host: String,
}

/// The document of `known`: everything of the root but the host that names it.
pub(crate) fn write(known: &KnownPullRequests) -> Result<String, KeptRootError> {
    let document = KeptKnownPullRequests {
        status: KeptStatus::of(known.status()),
        pull_requests: known.pull_requests().map(KeptPullRequest::of).collect(),
        merges: known.merges().map(KeptMerges::of).collect(),
    };
    serde_json::to_string(&document).or_raise(|| KeptRootError {
        host: known.host().to_string(),
    })
}

/// The root that `document` is, of the forge of `host`.
pub(crate) fn read(host: &str, document: &str) -> Result<KnownPullRequests, KeptRootError> {
    let unreadable = || KeptRootError {
        host: host.to_owned(),
    };
    let forge = ForgeHost::new(host).or_raise(unreadable)?;
    let document: KeptKnownPullRequests = serde_json::from_str(document).or_raise(unreadable)?;
    let pull_requests = document
        .pull_requests
        .into_iter()
        .map(|kept| kept.into_summary().or_raise(unreadable))
        .collect::<Result<Vec<_>, _>>()?;
    let merges = document
        .merges
        .into_iter()
        .map(|kept| kept.into_merges().or_raise(unreadable))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(
        KnownPullRequests::new(forge, pull_requests, document.status.into_status())
            .with_merges(merges),
    )
}

/// A part of a kept pull request that is no value of review.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the {part} of a kept pull request is not valid")]
struct KeptPartError {
    part: &'static str,
}

#[derive(Serialize, Deserialize)]
struct KeptKnownPullRequests {
    status: KeptStatus,
    pull_requests: Vec<KeptPullRequest>,
    /// What was merged from the branches of checkouts. A document of a build that kept none of it has no such key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    merges: Vec<KeptMerges>,
}

#[derive(Serialize, Deserialize)]
struct KeptMerges {
    repository: String,
    branch: String,
    pull_requests: Vec<KeptMerge>,
    /// No key when there is none. What a build before it kept has the key `unmerged`, which said too little of it and is
    /// not read: the forge says it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    not_merged: Option<KeptUnmerged>,
    gone_since: Option<DateTime<Utc>>,
}

#[derive(Serialize, Deserialize)]
struct KeptUnmerged {
    number: u64,
    state: KeptUnmergedState,
    title: String,
    base: String,
    url: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptUnmergedState {
    Open,
    Draft,
    Closed,
}

impl KeptUnmerged {
    fn of(unmerged: &Unmerged) -> Self {
        Self {
            number: unmerged.number.get(),
            state: match unmerged.state {
                UnmergedState::Open => KeptUnmergedState::Open,
                UnmergedState::Draft => KeptUnmergedState::Draft,
                UnmergedState::Closed => KeptUnmergedState::Closed,
            },
            title: unmerged.title.clone(),
            base: unmerged.base.as_str().to_owned(),
            url: unmerged.url.clone(),
        }
    }

    fn into_unmerged(self) -> Result<Unmerged, KeptPartError> {
        Ok(Unmerged {
            number: PullRequestNumber::new(self.number).or_raise(|| KeptPartError {
                part: "number of the one that was not merged",
            })?,
            state: match self.state {
                KeptUnmergedState::Open => UnmergedState::Open,
                KeptUnmergedState::Draft => UnmergedState::Draft,
                KeptUnmergedState::Closed => UnmergedState::Closed,
            },
            title: self.title,
            base: BranchName::new(&self.base).or_raise(|| KeptPartError {
                part: "base of the one that was not merged",
            })?,
            url: self.url,
        })
    }
}

#[derive(Serialize, Deserialize)]
struct KeptMerge {
    number: u64,
    head: String,
    at: DateTime<Utc>,
    /// No key in what a build before it kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    details: Option<KeptMergeDetails>,
}

#[derive(Serialize, Deserialize)]
struct KeptMergeDetails {
    title: String,
    base: String,
    url: String,
}

impl KeptMergeDetails {
    fn of(details: &MergedDetails) -> Self {
        Self {
            title: details.title.clone(),
            base: details.base.as_str().to_owned(),
            url: details.url.clone(),
        }
    }

    fn into_details(self) -> Result<MergedDetails, KeptPartError> {
        Ok(MergedDetails {
            title: self.title,
            base: BranchName::new(&self.base).or_raise(|| KeptPartError {
                part: "base of the merge",
            })?,
            url: self.url,
        })
    }
}

impl KeptMerges {
    fn of(known: &KnownMerges) -> Self {
        Self {
            repository: known.branch.change.repository.to_string(),
            branch: known.branch.change.branch.as_str().to_owned(),
            pull_requests: known
                .branch
                .pull_requests
                .iter()
                .map(|merged| KeptMerge {
                    number: merged.number.get(),
                    head: merged.head.as_str().to_owned(),
                    at: merged.at,
                    details: merged.details.as_ref().map(KeptMergeDetails::of),
                })
                .collect(),
            not_merged: known.branch.unmerged.as_ref().map(KeptUnmerged::of),
            gone_since: known.gone_since,
        }
    }

    fn into_merges(self) -> Result<KnownMerges, KeptPartError> {
        let not_valid = |part| move || KeptPartError { part };
        let pull_requests = self
            .pull_requests
            .into_iter()
            .map(|kept| {
                Ok(MergedPullRequest {
                    number: PullRequestNumber::new(kept.number).or_raise(not_valid("number"))?,
                    head: CommitId::new(&kept.head).or_raise(not_valid("merged head"))?,
                    at: kept.at,
                    details: kept
                        .details
                        .map(KeptMergeDetails::into_details)
                        .transpose()?,
                })
            })
            .collect::<Result<Vec<_>, KeptPartError>>()?;
        Ok(KnownMerges {
            branch: MergedBranch {
                change: ChangeId {
                    repository: self
                        .repository
                        .parse::<Repository>()
                        .or_raise(not_valid("repository"))?,
                    branch: BranchName::new(&self.branch).or_raise(not_valid("merged branch"))?,
                },
                pull_requests,
                unmerged: self
                    .not_merged
                    .map(KeptUnmerged::into_unmerged)
                    .transpose()?,
            },
            gone_since: self.gone_since,
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum KeptStatus {
    Waiting,
    Current {
        at: DateTime<Utc>,
    },
    Old {
        since: DateTime<Utc>,
        error: KeptFeedError,
    },
}

impl KeptStatus {
    fn of(status: &SourceStatus) -> Self {
        match status {
            SourceStatus::Waiting => Self::Waiting,
            SourceStatus::Current { at } => Self::Current { at: *at },
            SourceStatus::Old { since, error } => Self::Old {
                since: *since,
                error: KeptFeedError::of(error),
            },
        }
    }

    fn into_status(self) -> SourceStatus {
        match self {
            Self::Waiting => SourceStatus::Waiting,
            Self::Current { at } => SourceStatus::Current { at },
            Self::Old { since, error } => SourceStatus::Old {
                since,
                error: error.into_error(),
            },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum KeptFeedError {
    NotSignedIn,
    /// A build from before leaves out a forge with this, and asks it anew.
    ProgramMissing {
        program: String,
    },
    AskedToWait {
        until: DateTime<Utc>,
    },
    Unreachable {
        reason: String,
    },
    SwitchedOff,
}

impl KeptFeedError {
    fn of(error: &FeedError) -> Self {
        match error {
            FeedError::NotSignedIn => Self::NotSignedIn,
            FeedError::ProgramMissing { program } => Self::ProgramMissing {
                program: program.clone(),
            },
            FeedError::SwitchedOff => Self::SwitchedOff,
            FeedError::AskedToWait { until } => Self::AskedToWait { until: *until },
            FeedError::Unreachable { reason } => Self::Unreachable {
                reason: reason.clone(),
            },
        }
    }

    fn into_error(self) -> FeedError {
        match self {
            Self::NotSignedIn => FeedError::NotSignedIn,
            Self::ProgramMissing { program } => FeedError::ProgramMissing { program },
            Self::SwitchedOff => FeedError::SwitchedOff,
            Self::AskedToWait { until } => FeedError::AskedToWait { until },
            Self::Unreachable { reason } => FeedError::Unreachable { reason },
        }
    }
}

#[derive(Serialize, Deserialize)]
struct KeptPullRequest {
    repository: String,
    number: u64,
    title: String,
    author: String,
    draft: bool,
    head: String,
    head_commit: String,
    base: String,
    from_fork: bool,
    /// `null` when the forge did not say them.
    checks: Option<KeptChecks>,
    updated_at: DateTime<Utc>,
    url: String,
    concern: Option<KeptConcern>,
    fetch: KeptFetchSource,
    stack: Option<KeptStack>,
}

#[derive(Serialize, Deserialize)]
struct KeptChecks {
    passed: u32,
    failed: u32,
    running: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptConcern {
    OpenedByMe,
    AsksMyReview,
}

#[derive(Serialize, Deserialize)]
struct KeptFetchSource {
    address: String,
    head_ref: String,
}

#[derive(Serialize, Deserialize)]
struct KeptStack {
    id: String,
    position: u32,
    size: u32,
}

impl KeptPullRequest {
    fn of(summary: &PullRequestSummary) -> Self {
        Self {
            repository: summary.repository.to_string(),
            number: summary.number.get(),
            title: summary.title.clone(),
            author: summary.author.clone(),
            draft: summary.draft,
            head: summary.head.as_str().to_owned(),
            head_commit: summary.head_commit.as_str().to_owned(),
            base: summary.base.as_str().to_owned(),
            from_fork: summary.from_fork,
            checks: match summary.checks {
                Checks::Counted(counts) => Some(KeptChecks {
                    passed: counts.passed,
                    failed: counts.failed,
                    running: counts.running,
                }),
                Checks::NotSaid => None,
            },
            updated_at: summary.updated_at,
            url: summary.url.clone(),
            concern: summary.concern.map(|concern| match concern {
                Concern::OpenedByMe => KeptConcern::OpenedByMe,
                Concern::AsksMyReview => KeptConcern::AsksMyReview,
            }),
            fetch: KeptFetchSource {
                address: summary.fetch.address.clone(),
                head_ref: summary.fetch.head_ref.clone(),
            },
            stack: summary.stack.as_ref().map(|stack| KeptStack {
                id: stack.id.clone(),
                position: stack.position,
                size: stack.size,
            }),
        }
    }

    fn into_summary(self) -> Result<PullRequestSummary, KeptPartError> {
        let not_valid = |part| move || KeptPartError { part };
        Ok(PullRequestSummary {
            repository: self
                .repository
                .parse::<Repository>()
                .or_raise(not_valid("repository"))?,
            number: PullRequestNumber::new(self.number).or_raise(not_valid("number"))?,
            title: self.title,
            author: self.author,
            draft: self.draft,
            head: BranchName::new(&self.head).or_raise(not_valid("head branch"))?,
            head_commit: CommitId::new(&self.head_commit).or_raise(not_valid("head commit"))?,
            base: BranchName::new(&self.base).or_raise(not_valid("base branch"))?,
            from_fork: self.from_fork,
            checks: match self.checks {
                Some(checks) => Checks::Counted(CheckCounts {
                    passed: checks.passed,
                    failed: checks.failed,
                    running: checks.running,
                }),
                None => Checks::NotSaid,
            },
            updated_at: self.updated_at,
            url: self.url,
            concern: self.concern.map(|concern| match concern {
                KeptConcern::OpenedByMe => Concern::OpenedByMe,
                KeptConcern::AsksMyReview => Concern::AsksMyReview,
            }),
            fetch: FetchSource {
                address: self.fetch.address,
                head_ref: self.fetch.head_ref,
            },
            stack: self.stack.map(|stack| ForgeStack {
                id: stack.id,
                position: stack.position,
                size: stack.size,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::{Value, json};

    use super::*;

    const FORGE: &str = "example.com";
    const WIDGETS: &str = "example.com/acme/widgets";
    const HEAD: &str = "1111111111111111111111111111111111111111";

    fn at(hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 30, hour, minute, 0)
            .single()
            .expect("a moment")
    }

    /// A draft of mine in a stack, and how GitHub lays its commits out.
    fn pull_request() -> PullRequestSummary {
        PullRequestSummary {
            repository: WIDGETS.parse().expect("a repository"),
            number: PullRequestNumber::new(104).expect("a pull request number"),
            title: "Add the login form".to_owned(),
            author: "me".to_owned(),
            draft: true,
            head: BranchName::new("feature/login").expect("a branch name"),
            head_commit: CommitId::new(HEAD).expect("a commit"),
            base: BranchName::new("main").expect("a branch name"),
            from_fork: false,
            checks: Checks::Counted(CheckCounts {
                passed: 3,
                failed: 1,
                running: 2,
            }),
            updated_at: at(8, 30),
            url: "https://example.com/acme/widgets/pull/104".to_owned(),
            concern: Some(Concern::OpenedByMe),
            fetch: FetchSource {
                address: "https://example.com/acme/widgets.git".to_owned(),
                head_ref: "refs/pull/104/head".to_owned(),
            },
            stack: Some(ForgeStack {
                id: "stack-7".to_owned(),
                position: 2,
                size: 3,
            }),
        }
    }

    /// The document of [`pull_request`], as the database keeps it.
    fn kept_pull_request() -> Value {
        json!({
            "repository": WIDGETS,
            "number": 104,
            "title": "Add the login form",
            "author": "me",
            "draft": true,
            "head": "feature/login",
            "head_commit": HEAD,
            "base": "main",
            "from_fork": false,
            "checks": { "passed": 3, "failed": 1, "running": 2 },
            "updated_at": "2026-11-30T08:30:00Z",
            "url": "https://example.com/acme/widgets/pull/104",
            "concern": "opened-by-me",
            "fetch": {
                "address": "https://example.com/acme/widgets.git",
                "head_ref": "refs/pull/104/head",
            },
            "stack": { "id": "stack-7", "position": 2, "size": 3 },
        })
    }

    fn written(known: &KnownPullRequests) -> Value {
        let document = write(known).expect("a root is written");
        serde_json::from_str(&document).expect("a document is JSON")
    }

    #[test]
    fn checks_that_were_not_said_are_kept_as_that_and_not_as_none() {
        let summary = PullRequestSummary {
            checks: Checks::NotSaid,
            ..pull_request()
        };

        let kept = serde_json::to_value(KeptPullRequest::of(&summary)).unwrap();
        assert_eq!(kept["checks"], Value::Null);
        let kept: KeptPullRequest = serde_json::from_value(kept).unwrap();
        assert_eq!(kept.into_summary().unwrap(), summary);
    }

    #[test]
    fn a_root_is_one_document_with_its_pull_requests_and_the_moment_they_are_as_of() {
        let known = KnownPullRequests::new(
            ForgeHost::new(FORGE).expect("a host"),
            [pull_request()],
            SourceStatus::Current { at: at(9, 2) },
        );

        let document = written(&known);

        assert_eq!(
            document,
            json!({
                "status": { "kind": "current", "at": "2026-11-30T09:02:00Z" },
                "pull_requests": [kept_pull_request()],
            })
        );
        assert_eq!(
            read(FORGE, &document.to_string()).expect("the document reads"),
            known
        );
    }

    #[test]
    fn what_was_merged_is_kept_by_its_branch_with_the_head_it_was_merged_at() {
        let known = KnownPullRequests::new(
            ForgeHost::new(FORGE).expect("a host"),
            [],
            SourceStatus::Waiting,
        )
        .with_merges([KnownMerges {
            branch: MergedBranch {
                change: ChangeId {
                    repository: WIDGETS.parse().expect("a repository"),
                    branch: BranchName::new("feature/login").expect("a branch name"),
                },
                pull_requests: vec![
                    MergedPullRequest {
                        number: PullRequestNumber::new(104).expect("a pull request number"),
                        head: CommitId::new(HEAD).expect("a commit"),
                        at: at(8, 45),
                        details: Some(MergedDetails {
                            title: "add login".into(),
                            base: BranchName::new("main").expect("a branch name"),
                            url: "https://example.com/acme/widgets/pull/104".into(),
                        }),
                    },
                    MergedPullRequest {
                        number: PullRequestNumber::new(103).expect("a pull request number"),
                        head: CommitId::new(HEAD).expect("a commit"),
                        at: at(8, 40),
                        details: None,
                    },
                ],
                unmerged: Some(Unmerged {
                    number: PullRequestNumber::new(102).expect("a pull request number"),
                    state: UnmergedState::Closed,
                    title: "try another login".into(),
                    base: BranchName::new("main").expect("a branch name"),
                    url: "https://example.com/acme/widgets/pull/102".into(),
                }),
            },
            gone_since: Some(at(9, 0)),
        }]);

        let document = written(&known);

        assert_eq!(
            document,
            json!({
                "status": { "kind": "waiting" },
                "pull_requests": [],
                "merges": [{
                    "repository": WIDGETS,
                    "branch": "feature/login",
                    "pull_requests": [
                        {
                            "number": 104,
                            "head": HEAD,
                            "at": "2026-11-30T08:45:00Z",
                            "details": {
                                "title": "add login",
                                "base": "main",
                                "url": "https://example.com/acme/widgets/pull/104",
                            },
                        },
                        { "number": 103, "head": HEAD, "at": "2026-11-30T08:40:00Z" },
                    ],
                    "not_merged": {
                        "number": 102,
                        "state": "closed",
                        "title": "try another login",
                        "base": "main",
                        "url": "https://example.com/acme/widgets/pull/102",
                    },
                    "gone_since": "2026-11-30T09:00:00Z",
                }],
            })
        );
        assert_eq!(
            read(FORGE, &document.to_string()).expect("the document reads"),
            known
        );
        let mut of_a_build_before = document;
        of_a_build_before["merges"][0]["unmerged"] = json!({ "kind": "open" });
        assert!(read(FORGE, &of_a_build_before.to_string()).is_ok());
    }

    #[test]
    fn a_root_of_a_forge_that_stopped_answering_says_since_when_and_why() {
        let known = KnownPullRequests::new(
            ForgeHost::new(FORGE).expect("a host"),
            [],
            SourceStatus::Old {
                since: at(9, 3),
                error: FeedError::AskedToWait { until: at(9, 13) },
            },
        );

        let document = written(&known);

        assert_eq!(
            document,
            json!({
                "status": {
                    "kind": "old",
                    "since": "2026-11-30T09:03:00Z",
                    "error": { "kind": "asked-to-wait", "until": "2026-11-30T09:13:00Z" },
                },
                "pull_requests": [],
            })
        );
        assert_eq!(
            read(FORGE, &document.to_string()).expect("the document reads"),
            known
        );
    }

    #[test]
    fn a_forge_whose_program_is_missing_is_kept_with_its_name() {
        let error = KeptFeedError::of(&FeedError::ProgramMissing {
            program: "gh".to_owned(),
        });
        let document = serde_json::to_value(error).expect("it is written");
        assert_eq!(
            document,
            json!({ "kind": "program-missing", "program": "gh" })
        );
    }

    #[test]
    fn a_document_that_is_no_root_is_not_read() {
        let waiting = json!({ "status": { "kind": "waiting" }, "pull_requests": [] });
        let mut half_a_commit = kept_pull_request();
        half_a_commit["head_commit"] = json!("1111111");
        let with_half_a_commit = json!({
            "status": { "kind": "waiting" },
            "pull_requests": [half_a_commit],
        });
        let unreadable = KeptRootError {
            host: FORGE.to_owned(),
        };

        assert!(read(FORGE, &waiting.to_string()).is_ok());
        for document in ["{}", "not a document", &with_half_a_commit.to_string()] {
            assert_eq!(
                read(FORGE, document).err().as_deref(),
                Some(&unreadable),
                "{document}"
            );
        }
        assert!(read("not a host", &waiting.to_string()).is_err());
    }
}
