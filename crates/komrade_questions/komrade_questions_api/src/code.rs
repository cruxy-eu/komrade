use std::num::NonZeroU32;

use komrade_kernel::{CommitId, Repository};
use serde::{Deserialize, Serialize};

use crate::QuestionText;

/// Lines that a question is about, as whoever asks read them:
/// `{ "repository": "github.com/acme/widgets", "path": "src/sync.rs", "from": { "is": "commit", "commit": "4f2c1e9…" },
/// "first": 88, "lines": ["fn sync() {", "}"] }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedCode {
    #[serde(flatten)]
    pub place: CodePlace,
    pub lines: Vec<QuestionText>,
}

/// Where lines of code are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodePlace {
    /// Missing for one that has no remote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<Repository>,
    /// From the root of the repository.
    pub path: String,
    pub from: CodeFrom,
    /// The number of the first line.
    pub first: NonZeroU32,
}

/// Where lines were read: `{ "is": "commit", "commit": "4f2c1e9…" }`, or `{ "is": "not-committed" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum CodeFrom {
    Commit {
        commit: CommitId,
    },
    /// On the disk, where the file was not as in the last commit.
    NotCommitted,
    #[serde(other)]
    Unknown,
}

/// Lines that a question is about, as the daemon tells of them. Its place stands next to `lines`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodePiece {
    #[serde(flatten)]
    pub place: CodePlace,
    pub lines: CodeLines,
}

/// `{ "are": "here", "text": ["fn sync() {", "}"], "shown": "as-read" }`, or `{ "are": "left-out", "count": 33 }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "are", rename_all = "kebab-case")]
pub enum CodeLines {
    Here {
        text: Vec<QuestionText>,
        shown: CodeShown,
    },
    /// [`ReadQuestion`](crate::ReadQuestion) brings them.
    LeftOut { count: usize },
    #[serde(other)]
    Unknown,
}

/// Whether lines are those of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CodeShown {
    AsRead,
    /// Something that cannot be shown was taken out of one or more: the file says something else than I see.
    Cleaned,
    #[serde(other)]
    Unknown,
}
