//! The commits and the files of a change: what git holds of it at one of its heads.

use std::collections::BTreeMap;
use std::sync::Arc;

use komrade_review_diff::{FileStatus, NewSince, Patch, PatchHash};

use crate::commits::{ChangeDiff, Commit, CommitRange};
use crate::contracts::FetchError;
use crate::vocabulary::CommitId;

/// How the commits and the files of a change stand.
///
/// They are read in review's own clone, at the head that is shown to who follows the change: the one that its forge names,
/// or the one that a checkout has. Until they are there, this says why they are not.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ChangeFiles {
    /// Nobody names a head to read: no forge knows a pull request of the change, and no checkout says the commit that it has
    /// its branch at.
    #[default]
    NoPullRequest,
    /// The change is at this head on this machine alone, and no checkout says which branch to compare it with.
    NoBase { head: CommitId },
    /// The commits of this head are on their way: review's clones were asked, and have not answered.
    Fetching { head: CommitId },
    /// The commits and the files of the change at its head.
    Ready(Arc<FilesAtHead>),
    /// The commits of this head are there, and its diff has more bytes than review [shows](crate::ReviewConfig). The next
    /// head is read again.
    TooLarge { head: CommitId },
    /// The commits of this head are not there, and why.
    /// They are asked for again when someone starts to look at the change, and when I refresh.
    Unavailable { head: CommitId, error: FetchError },
}

impl ChangeFiles {
    /// The head that they are, or will be, the files of.
    pub fn head(&self) -> Option<&CommitId> {
        match self {
            Self::NoPullRequest => None,
            Self::NoBase { head }
            | Self::Fetching { head }
            | Self::TooLarge { head }
            | Self::Unavailable { head, .. } => Some(head),
            Self::Ready(files) => Some(&files.range.head),
        }
    }

    pub(crate) fn ready(&self) -> Option<&Arc<FilesAtHead>> {
        match self {
            Self::Ready(files) => Some(files),
            Self::NoPullRequest
            | Self::NoBase { .. }
            | Self::Fetching { .. }
            | Self::TooLarge { .. }
            | Self::Unavailable { .. } => None,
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
    /// The hash of what the change does at each path, which a viewed mark keeps. A file that became a link has two patches
    /// under one path, and both are in it.
    hashes: BTreeMap<String, PatchHash>,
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
        let mut at_path: BTreeMap<&str, String> = BTreeMap::new();
        for (file, patch) in &files {
            at_path.entry(file.path()).or_default().push_str(patch);
        }
        let hashes = at_path
            .into_iter()
            .map(|(path, patches)| (path.to_owned(), PatchHash::of(&patches)))
            .collect();
        Some(Self {
            range,
            commits: diff.commits,
            files: files
                .iter()
                .map(|(file, patch)| ChangedFile {
                    path: file.path().to_owned(),
                    status: file.status().clone(),
                    binary: file.is_binary(),
                    added: file.added(),
                    removed: file.removed(),
                    patch: (*patch).to_owned(),
                })
                .collect(),
            hashes,
        })
    }

    /// The hash of what the change does at `path`, when it does anything there.
    pub(crate) fn hash_at(&self, path: &str) -> Option<&PatchHash> {
        self.hashes.get(path)
    }

    /// What is new in the files since the change was as `seen` has it, each of them in their order here.
    /// `None` when that is no text in the unified format.
    ///
    /// It can take seconds when a tool made a large file, so whoever carries out [`Output::Compare`](crate::Output)
    /// calls it, and review never does.
    pub fn new_since(&self, seen: &ChangeDiff) -> Option<NewSince> {
        let now: String = self.files.iter().map(|file| file.patch.as_str()).collect();
        NewSince::read(&seen.patch, &now).ok()
    }
}
