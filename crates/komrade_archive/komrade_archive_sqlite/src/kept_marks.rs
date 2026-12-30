//! What the database keeps of the marks of a change, as a document of its own, and how they are read back.
//!
//! The marks of a change are kept whole, as one JSON document under the change, so saving them is one statement.
//! The document is this crate's own type: a change inside review changes what is kept only where this module says
//! so.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use exn::{Result, ResultExt};
use komrade_kernel::Repository;
use komrade_review::{
    BranchName, ChangeId, ChangeMarks, CommitId, CommitIdError, CommitRange, PatchHash, ReviewId,
};
use serde::{Deserialize, Serialize};

/// What is kept under a change is no marks that this build reads, or marks could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "what is kept of the change `{branch}` of `{repository}` is not what this build keeps of a change"
)]
pub(crate) struct KeptMarksError {
    repository: String,
    branch: String,
}

/// The document of `marks`: everything of the root but the change that names it.
pub(crate) fn write(marks: &ChangeMarks) -> Result<String, KeptMarksError> {
    let document = KeptChangeMarks {
        read: marks.read().map(ToString::to_string),
        seen: marks.seen().map(|seen| KeptSeenMark {
            head: seen.head.to_string(),
            base: seen.base.to_string(),
        }),
        reviewed: marks.reviewed().map(|review| review.0),
        viewed: marks
            .viewed()
            .iter()
            .map(|(path, patch)| (path.clone(), patch.to_string()))
            .collect(),
        gone_since: marks.gone_since(),
    };
    serde_json::to_string(&document).or_raise(|| KeptMarksError {
        repository: marks.change().repository.to_string(),
        branch: marks.change().branch.to_string(),
    })
}

/// The marks that `document` is, of the change of `branch` of `repository`.
pub(crate) fn read(
    repository: &str,
    branch: &str,
    document: &str,
) -> Result<ChangeMarks, KeptMarksError> {
    let unreadable = || KeptMarksError {
        repository: repository.to_owned(),
        branch: branch.to_owned(),
    };
    let change = ChangeId {
        repository: repository.parse::<Repository>().or_raise(unreadable)?,
        branch: BranchName::new(branch).or_raise(unreadable)?,
    };
    let document: KeptChangeMarks = serde_json::from_str(document).or_raise(unreadable)?;
    let read = document
        .read
        .map(|read| CommitId::new(&read))
        .transpose()
        .or_raise(unreadable)?;
    let seen = document
        .seen
        .map(|seen| {
            Ok::<_, CommitIdError>(CommitRange {
                base: CommitId::new(&seen.base)?,
                head: CommitId::new(&seen.head)?,
            })
        })
        .transpose()
        .or_raise(unreadable)?;
    let viewed = document
        .viewed
        .into_iter()
        .map(|(path, patch)| Ok((path, PatchHash::new(&patch).or_raise(unreadable)?)))
        .collect::<Result<_, KeptMarksError>>()?;
    Ok(ChangeMarks::new(change, read, document.gone_since)
        .with_seen(seen)
        .with_reviewed(document.reviewed.map(ReviewId))
        .with_viewed(viewed))
}

#[derive(Serialize, Deserialize)]
struct KeptChangeMarks {
    read: Option<String>,
    /// Marks that were kept before version 15 have none of these two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seen: Option<KeptSeenMark>,
    /// The number of the last finished review that set the seen mark, since version 19.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reviewed: Option<u32>,
    /// The hash of the patch of each file that I viewed, by the path of the file.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    viewed: BTreeMap<String, String>,
    gone_since: Option<DateTime<Utc>>,
}

#[derive(Serialize, Deserialize)]
struct KeptSeenMark {
    head: String,
    base: String,
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::{Value, json};

    use super::*;

    const WIDGETS: &str = "example.com/acme/widgets";
    const BRANCH: &str = "feature/one";
    const READ: &str = "1111111111111111111111111111111111111111";

    fn marks(gone_since: Option<DateTime<Utc>>) -> ChangeMarks {
        let change = ChangeId {
            repository: WIDGETS.parse().expect("a repository"),
            branch: BranchName::new(BRANCH).expect("a branch"),
        };
        ChangeMarks::new(
            change,
            Some(CommitId::new(READ).expect("a commit")),
            gone_since,
        )
    }

    fn written(marks: &ChangeMarks) -> Value {
        let document = write(marks).expect("the marks are written");
        serde_json::from_str(&document).expect("a document is JSON")
    }

    #[test]
    fn the_marks_of_a_change_are_one_document_with_its_read_mark_and_since_when_it_is_gone() {
        let gone_since = chrono::Utc
            .with_ymd_and_hms(2026, 11, 30, 9, 2, 0)
            .single()
            .expect("a moment");
        let known = marks(None);
        let gone = marks(Some(gone_since));

        assert_eq!(written(&known), json!({ "read": READ, "gone_since": null }));
        assert_eq!(
            written(&gone),
            json!({ "read": READ, "gone_since": "2026-11-30T09:02:00Z" })
        );
        for marks in [known, gone] {
            let document = written(&marks).to_string();
            assert_eq!(read(WIDGETS, BRANCH, &document).expect("it reads"), marks);
        }
    }

    #[test]
    fn the_seen_mark_and_the_viewed_marks_are_in_the_document_once_there_are_any() {
        let (head, base) = ("2".repeat(40), "0".repeat(40));
        let patch = "a1".repeat(32);
        let seen = CommitRange {
            base: CommitId::new(&base).expect("a commit"),
            head: CommitId::new(&head).expect("a commit"),
        };
        let viewed = [(
            "src/lib.rs".to_owned(),
            PatchHash::new(&patch).expect("a hash"),
        )];
        let marks = marks(None)
            .with_seen(Some(seen))
            .with_reviewed(Some(ReviewId(3)))
            .with_viewed(viewed.into());

        let document = written(&marks);
        assert_eq!(
            document,
            json!({
                "read": READ,
                "seen": { "head": head, "base": base },
                "reviewed": 3,
                "viewed": { "src/lib.rs": patch },
                "gone_since": null,
            })
        );
        let read_back = read(WIDGETS, BRANCH, &document.to_string());
        assert_eq!(read_back.expect("it reads"), marks);
    }

    #[test]
    fn a_document_that_is_no_marks_is_not_read() {
        let half_a_commit = json!({ "read": "1111111", "gone_since": null }).to_string();
        let fine = written(&marks(None)).to_string();

        let half_a_hash =
            json!({ "read": null, "viewed": { "a": "a1" }, "gone_since": null }).to_string();
        for document in ["[]", "not a document", &half_a_commit, &half_a_hash] {
            assert!(read(WIDGETS, BRANCH, document).is_err(), "{document}");
        }
        assert!(read("widgets", BRANCH, &fine).is_err());
        assert!(read(WIDGETS, "not a branch..", &fine).is_err());
    }
}
