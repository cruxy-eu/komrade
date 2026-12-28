//! The files of one worktree, as a subject: git's index is read and watched only while somebody follows it.

use std::collections::BTreeSet;
use std::path::PathBuf;

use komrade_control_api::Subject;
use serde::{Deserialize, Serialize};

use crate::Workspaces;

/// The files of one worktree, as a subject of the control plane:
/// `/api/workspaces/subjects/worktree-files/stream?path=/git/kp/main`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorktreeFiles;

impl Subject for WorktreeFiles {
    type Feature = Workspaces;
    const KIND: &'static str = "worktree-files";
    type Name = FilesIn;
    type State = FileList;
    type Change = FileListChange;
}

/// What names the files: the worktree they are in, by its path in the [`Tree`](crate::Tree). As a query:
/// `?path=/git/kp/main`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FilesIn {
    pub path: PathBuf,
}

/// The files of one worktree, as far as they are known.
///
/// `{ "files": "listed", "paths": ["Cargo.toml", "src/lib.rs"], "left_out": 0 }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "files", rename_all = "kebab-case")]
pub enum FileList {
    /// They are being read for the first time.
    #[default]
    Reading,
    /// These are the ones that git tracks.
    Listed {
        /// Below the worktree, in the order of their bytes, each once.
        paths: Vec<String>,
        /// How many more there are, which are not listed.
        left_out: u64,
    },
    /// They cannot be read.
    Unavailable { reason: String },
}

/// What became of the files of one worktree.
///
/// `{ "change": "moved", "added": ["src/api.rs"], "gone": [], "left_out": 0 }` or
/// `{ "change": "stated", "list": { "files": "unavailable", "reason": "no worktree is there" } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum FileListChange {
    /// This is the whole list now.
    Stated { list: FileList },
    /// Of the files that were listed these are gone, and these came.
    Moved {
        added: Vec<String>,
        gone: Vec<String>,
        left_out: u64,
    },
}

impl FileList {
    /// What makes this list `now`, or none when it is.
    pub fn change_to(&self, now: &Self) -> Option<FileListChange> {
        if self == now {
            return None;
        }
        let (Self::Listed { paths: before, .. }, Self::Listed { paths, left_out }) = (self, now)
        else {
            return Some(FileListChange::Stated { list: now.clone() });
        };
        let missing_in = |all: &[String], some: &[String]| -> Vec<String> {
            let missing = some.iter().filter(|path| all.binary_search(path).is_err());
            missing.cloned().collect()
        };
        Some(FileListChange::Moved {
            added: missing_in(before, paths),
            gone: missing_in(paths, before),
            left_out: *left_out,
        })
    }

    /// The list with `change` applied.
    pub fn apply(&mut self, change: FileListChange) {
        match change {
            FileListChange::Stated { list } => *self = list,
            FileListChange::Moved {
                added,
                gone,
                left_out: more,
            } => {
                let Self::Listed { paths, left_out } = self else {
                    return;
                };
                let gone: BTreeSet<String> = gone.into_iter().collect();
                paths.retain(|path| !gone.contains(path));
                paths.extend(added);
                paths.sort_unstable();
                paths.dedup();
                *left_out = more;
            }
        }
    }
}
