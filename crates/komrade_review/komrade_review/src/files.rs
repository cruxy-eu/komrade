//! The commits and the files of a change: what git holds of it at the head of its pull request.

use std::sync::Arc;

use komrade_review_diff::{FileStatus, Patch};

use crate::commits::{ChangeDiff, Commit, CommitRange};
use crate::contracts::FetchError;
use crate::vocabulary::CommitId;

/// How the commits and the files of a change stand.
///
/// They are read in review's own clone, at the head that the forge of the change names, while someone follows
/// the change. Until they are there, this says why they are not.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ChangeFiles {
    /// No forge knows a pull request of the change, so nobody names a head to read.
    #[default]
    NoPullRequest,
    /// The commits of this head are on their way: review's clones were asked, and have not answered.
    Fetching { head: CommitId },
    /// The commits and the files of the change at its head.
    Ready(Arc<FilesAtHead>),
    /// The commits of this head are not there, and why.
    /// They are asked for again when someone starts to look at the change, and when I refresh.
    Unavailable { head: CommitId, error: FetchError },
}

impl ChangeFiles {
    /// The head that they are, or will be, the files of.
    pub fn head(&self) -> Option<&CommitId> {
        match self {
            Self::NoPullRequest => None,
            Self::Fetching { head } | Self::Unavailable { head, .. } => Some(head),
            Self::Ready(files) => Some(&files.range.head),
        }
    }

    pub(crate) fn ready(&self) -> Option<&Arc<FilesAtHead>> {
        match self {
            Self::Ready(files) => Some(files),
            Self::NoPullRequest | Self::Fetching { .. } | Self::Unavailable { .. } => None,
        }
    }
}

/// The commits and the files of a change at one head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesAtHead {
    /// The head, and the commit it is compared with.
    pub range: CommitRange,
    /// Each commit of the change, the oldest first.
    pub commits: Vec<Commit>,
    /// Each file that the change touches, in the order of the diff.
    pub files: Vec<ChangedFile>,
}

/// What a change does to one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// The path of the file after the change. Of a deleted file, the path it had.
    pub path: String,
    /// What happened to it, with the path it had before when it was moved or copied.
    pub status: FileStatus,
    /// Whether the file is no text. Such a file has no lines to show.
    pub binary: bool,
    /// How many lines the change adds to it.
    pub added: u32,
    /// How many lines the change removes from it.
    pub removed: u32,
    /// Its patch: the part of the diff that is about it, in the unified format, as git writes it.
    pub patch: String,
}

impl FilesAtHead {
    /// What `diff` holds of `range`, each file with its own patch.
    /// `None` when its patch is no text in the unified format.
    pub(crate) fn read(range: CommitRange, diff: ChangeDiff) -> Option<Self> {
        let files = Patch::split(&diff.patch).ok()?;
        Some(Self {
            range,
            commits: diff.commits,
            files: files
                .into_iter()
                .map(|(file, patch)| ChangedFile {
                    path: file.path().to_owned(),
                    status: file.status().clone(),
                    binary: file.is_binary(),
                    added: file.added(),
                    removed: file.removed(),
                    patch: patch.to_owned(),
                })
                .collect(),
        })
    }
}
