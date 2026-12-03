//! The files of a row: what its change does to each, as the state is told and holds it.

use komrade_review_diff::{FilePatch, Layout, Patch};

/// What a row changes, as the state is told.
///
/// Review will say it on the stream of a change. Until it does, [`crate::fixtures`] says it for the pull requests
/// of the inbox that the app holds itself, and nothing says it for the rows of a daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFiles {
    /// The diff of the change in the unified format, as git writes it.
    pub patch: String,
    /// The lines that are new since my last look.
    pub unseen: Vec<UnseenLines>,
}

/// A run of lines of one file that are new since my last look, by their numbers in the file after the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnseenLines {
    pub path: String,
    pub first: u32,
    pub last: u32,
}

/// How I want a diff laid out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiffStyle {
    /// Old and new in one column.
    Unified,
    /// Old on the left and new on the right.
    Split,
    /// In two columns when the code is as wide as [`SPLIT_FROM_COLUMNS`], and in one when it is not.
    #[default]
    SplitWhenWide,
}

/// How many columns of its font the code needs before [`DiffStyle::SplitWhenWide`] lays a diff out in two:
/// room for 80 columns of code on each side, next to the numbers and the sign of its lines.
pub const SPLIT_FROM_COLUMNS: u32 = 180;

impl DiffStyle {
    /// The layout this style comes to in code that has room for `columns` columns of its font.
    /// Code whose width nobody said yet is not wide.
    pub(crate) fn layout(self, columns: Option<u32>) -> Layout {
        let wide = columns.is_some_and(|columns| columns >= SPLIT_FROM_COLUMNS);
        match self {
            Self::Split => Layout::Split,
            Self::SplitWhenWide if wide => Layout::Split,
            Self::Unified | Self::SplitWhenWide => Layout::Unified,
        }
    }
}

/// What the state holds of what one row changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Files {
    Read {
        patch: Patch,
        unseen: Vec<UnseenLines>,
    },
    /// What was said is no patch.
    Unreadable,
}

impl Files {
    pub(crate) fn read(files: ChangedFiles) -> Self {
        match files.patch.parse() {
            Ok(patch) => Self::Read {
                patch,
                unseen: files.unseen,
            },
            Err(_) => Self::Unreadable,
        }
    }

    /// The paths of the files in the order they are listed, or none for what could not be read.
    pub(crate) fn paths(&self) -> Vec<&str> {
        match self {
            Self::Read { patch, .. } => in_folders(patch)
                .into_iter()
                .flat_map(|(_, files)| files)
                .map(FilePatch::path)
                .collect(),
            Self::Unreadable => Vec::new(),
        }
    }
}

/// The folder a path is in, and the name of its file: `src/lib.rs` is `lib.rs` in `src`.
/// A file at the root is in the folder with no name.
pub(crate) fn folder_and_name(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// The files of a patch by their folder: the folders in the order the patch first names them, and under each its
/// files in the order of the patch.
pub(crate) fn in_folders(patch: &Patch) -> Vec<(&str, Vec<&FilePatch>)> {
    let mut folders: Vec<(&str, Vec<&FilePatch>)> = Vec::new();
    for file in patch.files() {
        let (folder, _) = folder_and_name(file.path());
        match folders.iter_mut().find(|(listed, _)| *listed == folder) {
            Some((_, files)) => files.push(file),
            None => folders.push((folder, vec![file])),
        }
    }
    folders
}
