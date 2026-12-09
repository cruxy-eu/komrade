//! The files of a change: what it does to each, as the state holds it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use komrade_hq_shell::FilePath;
use komrade_review_api::ChangedFile;
use komrade_review_diff::{FilePatch, Layout, Patch};

use crate::generated::is_generated;
use crate::view::{FileView, TreeRow};

/// A run of lines of one file that are new since my last look, by their numbers in the file after the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnseenLines {
    pub path: FilePath,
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

/// What the state holds of the files of a change at one head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Files {
    /// Shared with the view that shows every file, which lays them out as they come in sight.
    Read(Arc<ReadFiles>),
    /// What was said is no patch.
    Unreadable,
}

impl Files {
    /// Reads the files of a change as review says them: the patches of its files, one after the other, are its
    /// diff. `unseen` are its lines that are new since my last look.
    pub(crate) fn read(files: &[ChangedFile], unseen: Vec<UnseenLines>) -> Self {
        let diff: String = files.iter().map(|file| file.patch.as_str()).collect();
        match diff.parse() {
            Ok(patch) => Self::Read(Arc::new(ReadFiles::of(patch, unseen))),
            Err(_) => Self::Unreadable,
        }
    }

    /// The same files, with other lines that are new since my last look.
    pub(crate) fn with_unseen(self, unseen: Vec<UnseenLines>) -> Self {
        match self {
            Self::Read(read) => {
                let patch = Arc::unwrap_or_clone(read).patch;
                Self::Read(Arc::new(ReadFiles::of(patch, unseen)))
            }
            Self::Unreadable => Self::Unreadable,
        }
    }
}

/// A change that was read, with everything about its files that stays the same until it is said again: it is
/// worked out once, when the files arrive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReadFiles {
    patch: Patch,
    unseen: Vec<UnseenLines>,
    /// How many lines the change adds, over all its files.
    added: u32,
    /// How many lines the change removes, over all its files.
    removed: u32,
    /// The folders and their files, in the order they are drawn.
    tree: Arc<[TreeRow]>,
    /// The files in the order they are listed.
    listed: Vec<Listed>,
    /// Where each path is in `listed`.
    by_path: BTreeMap<FilePath, usize>,
}

/// One file as it is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Listed {
    /// Where it is among the files of the patch.
    file: usize,
    /// Where its row is in the tree.
    row: usize,
    /// How many lines its hunks have.
    lines: usize,
    /// How many rows its hunks take with their headers, in one column and in two.
    unified: usize,
    split: usize,
}

impl ReadFiles {
    fn of(patch: Patch, unseen: Vec<UnseenLines>) -> Self {
        let with_unseen: BTreeSet<&str> = unseen.iter().map(|lines| lines.path.as_str()).collect();
        let mut tree = Vec::new();
        let mut listed = Vec::new();
        let mut by_path = BTreeMap::new();
        let (mut added, mut removed) = (0, 0);
        for (folder, files) in in_folders(&patch) {
            if !folder.is_empty() {
                tree.push(TreeRow::Folder {
                    path: folder.to_owned(),
                });
            }
            for at in files {
                let file = &patch.files()[at];
                let view = file_view(file, with_unseen.contains(file.path()));
                added += view.added;
                removed += view.removed;
                by_path.entry(view.path.clone()).or_insert(listed.len());
                let rows = |layout| -> usize {
                    let hunks = file.hunks().iter();
                    hunks.map(|hunk| 1 + hunk.row_count(layout)).sum()
                };
                listed.push(Listed {
                    file: at,
                    row: tree.len(),
                    lines: file.hunks().iter().map(|hunk| hunk.lines().len()).sum(),
                    unified: rows(Layout::Unified),
                    split: rows(Layout::Split),
                });
                tree.push(TreeRow::File(view));
            }
        }
        Self {
            patch,
            unseen,
            added,
            removed,
            tree: tree.into(),
            listed,
            by_path,
        }
    }

    /// How many files the change has.
    pub(crate) fn count(&self) -> usize {
        self.listed.len()
    }

    pub(crate) fn added(&self) -> u32 {
        self.added
    }

    pub(crate) fn removed(&self) -> u32 {
        self.removed
    }

    pub(crate) fn tree(&self) -> Arc<[TreeRow]> {
        Arc::clone(&self.tree)
    }

    /// Where the file at `path` is among the listed files.
    pub(crate) fn position_of(&self, path: &FilePath) -> Option<usize> {
        self.by_path.get(path).copied()
    }

    /// The file at `position` among the listed files.
    pub(crate) fn file(&self, position: usize) -> Option<ListedFile<'_>> {
        let listed = self.listed.get(position)?;
        let TreeRow::File(view) = &self.tree[listed.row] else {
            return None;
        };
        Some(ListedFile {
            patch: &self.patch.files()[listed.file],
            view,
            row: listed.row,
            lines: listed.lines,
        })
    }

    /// How many rows the hunks of the file at `position` take in `layout`, each under its header.
    pub(crate) fn hunk_rows(&self, position: usize, layout: Layout) -> usize {
        self.listed.get(position).map_or(0, |listed| match layout {
            Layout::Unified => listed.unified,
            Layout::Split => listed.split,
        })
    }

    /// The lines of the file at `path` that are new since my last look.
    pub(crate) fn unseen_in<'a>(
        &'a self,
        path: &'a FilePath,
    ) -> impl Iterator<Item = &'a UnseenLines> {
        self.unseen.iter().filter(move |lines| lines.path == *path)
    }
}

/// One listed file: what the change does to it, how the tree lists it, and where its row is in the tree.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ListedFile<'a> {
    pub(crate) patch: &'a FilePatch,
    pub(crate) view: &'a FileView,
    pub(crate) row: usize,
    /// How many lines its hunks have.
    pub(crate) lines: usize,
}

fn file_view(file: &FilePatch, unseen: bool) -> FileView {
    let (folder, name) = folder_and_name(file.path());
    FileView {
        path: FilePath::new(file.path()),
        name: name.to_owned(),
        in_folder: !folder.is_empty(),
        status: file.status().clone(),
        added: file.added(),
        removed: file.removed(),
        unseen,
        generated: is_generated(file.path()),
    }
}

/// The folder a path is in, and the name of its file: `src/lib.rs` is `lib.rs` in `src`.
/// A file at the root is in the folder with no name.
fn folder_and_name(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// The files of a patch by their folder: the folders in the order the patch first names them, and under each its
/// files in the order of the patch, each by where it is among the files of the patch.
fn in_folders(patch: &Patch) -> Vec<(&str, Vec<usize>)> {
    let mut folders: Vec<(&str, Vec<usize>)> = Vec::new();
    let mut known: BTreeMap<&str, usize> = BTreeMap::new();
    for (at, file) in patch.files().iter().enumerate() {
        let (folder, _) = folder_and_name(file.path());
        let index = *known.entry(folder).or_insert_with(|| {
            folders.push((folder, Vec::new()));
            folders.len() - 1
        });
        folders[index].1.push(at);
    }
    folders
}
