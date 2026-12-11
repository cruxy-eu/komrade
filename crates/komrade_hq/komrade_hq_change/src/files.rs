//! The files of a change: what it does to each, as the state holds it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use komrade_hq_shell::FilePath;
use komrade_review_api::ChangedFile;
use komrade_review_diff::{FilePatch, FileStatus, Layout, Patch};

use crate::generated::is_generated;
use crate::tree::{FolderPath, Tree, TreeRow, TreeView};
use crate::view::{FileView, Gutter};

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
    /// The folders and their files, nested, in the order they are drawn.
    tree: Tree,
    /// The files in the order they are listed.
    listed: Vec<Listed>,
    /// Where each path is in `listed`.
    by_path: BTreeMap<FilePath, usize>,
    /// How many characters the longest line of the change has.
    widest: usize,
    /// The widest gutter of any of its files.
    widest_gutter: Gutter,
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
    /// How many digits the numbers of its lines have, on each side.
    gutter: Gutter,
    /// How many characters its longest line has.
    widest: usize,
}

impl ReadFiles {
    fn of(patch: Patch, unseen: Vec<UnseenLines>) -> Self {
        let with_unseen: BTreeSet<&str> = unseen.iter().map(|lines| lines.path.as_str()).collect();
        let tree = Tree::grow(patch.files().iter().map(FilePatch::path), |at, depth| {
            let file = &patch.files()[at];
            file_view(file, depth, with_unseen.contains(file.path()))
        });
        let mut listed = Vec::new();
        let mut by_path = BTreeMap::new();
        let (mut added, mut removed) = (0, 0);
        for &(row, at) in tree.files() {
            let TreeRow::File(view) = &tree.rows()[row] else {
                continue;
            };
            let file = &patch.files()[at];
            added += view.added;
            removed += view.removed;
            by_path.entry(view.path.clone()).or_insert(listed.len());
            let rows = |layout| -> usize {
                let hunks = file.hunks().iter();
                hunks.map(|hunk| 1 + hunk.row_count(layout)).sum()
            };
            listed.push(Listed {
                file: at,
                row,
                lines: file.hunks().iter().map(|hunk| hunk.lines().len()).sum(),
                unified: rows(Layout::Unified),
                split: rows(Layout::Split),
                gutter: gutter_of(file),
                widest: widest_of(file),
            });
        }
        let widest_side = |side: fn(&Gutter) -> Option<u32>| {
            listed
                .iter()
                .filter_map(|listed: &Listed| side(&listed.gutter))
                .max()
        };
        let widest_gutter = Gutter {
            old: widest_side(|gutter| gutter.old),
            new: widest_side(|gutter| gutter.new),
        };
        Self {
            patch,
            unseen,
            added,
            removed,
            tree,
            widest: listed.iter().map(|listed| listed.widest).max().unwrap_or(0),
            widest_gutter,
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

    /// The tree with the folders at `collapsed` collapsed.
    pub(crate) fn tree(&self, collapsed: &BTreeSet<FolderPath>) -> TreeView {
        self.tree.view(collapsed)
    }

    /// Whether the change has a folder at `path`.
    pub(crate) fn has_folder(&self, path: &FolderPath) -> bool {
        self.tree.has(path)
    }

    /// The folder that holds the row `row` of the tree itself, when a folder holds it.
    pub(crate) fn folder_of(&self, row: usize) -> Option<&FolderPath> {
        self.tree.holder_of(row)
    }

    /// Every folder that holds the row `row` of the tree.
    pub(crate) fn folders_of(&self, row: usize) -> impl Iterator<Item = &FolderPath> {
        self.tree.holders_of(row)
    }

    /// Where the file at `path` is among the listed files.
    pub(crate) fn position_of(&self, path: &FilePath) -> Option<usize> {
        self.by_path.get(path).copied()
    }

    /// The file at `position` among the listed files.
    pub(crate) fn file(&self, position: usize) -> Option<ListedFile<'_>> {
        let listed = self.listed.get(position)?;
        let TreeRow::File(view) = &self.tree.rows()[listed.row] else {
            return None;
        };
        Some(ListedFile {
            patch: &self.patch.files()[listed.file],
            view,
            row: listed.row,
            lines: listed.lines,
            gutter: listed.gutter,
        })
    }

    /// How many rows the hunks of the file at `position` take in `layout`, each under its header.
    pub(crate) fn hunk_rows(&self, position: usize, layout: Layout) -> usize {
        self.listed.get(position).map_or(0, |listed| match layout {
            Layout::Unified => listed.unified,
            Layout::Split => listed.split,
        })
    }

    /// How many characters the longest line of the file at `position` has.
    pub(crate) fn widest_in(&self, position: usize) -> usize {
        self.listed.get(position).map_or(0, |listed| listed.widest)
    }

    /// How many characters the longest line of the change has.
    pub(crate) fn widest(&self) -> usize {
        self.widest
    }

    /// The widest gutter of any file of the change.
    pub(crate) fn widest_gutter(&self) -> Gutter {
        self.widest_gutter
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
    pub(crate) gutter: Gutter,
}

/// How many digits the last number of a line of `file` has on each side: none on the side of a file that the
/// change made, or removed.
fn gutter_of(file: &FilePatch) -> Gutter {
    let last = |range: fn(&komrade_review_diff::Hunk) -> komrade_review_diff::LineRange| {
        let hunks = file.hunks().iter().map(range);
        let last = hunks
            .map(|range| (range.start + range.count).saturating_sub(1))
            .max();
        digits(last.unwrap_or(0))
    };
    let (old, new) = match file.status() {
        FileStatus::Added => (None, Some(last(|hunk| hunk.new_lines()))),
        FileStatus::Deleted => (Some(last(|hunk| hunk.old_lines())), None),
        FileStatus::Modified | FileStatus::Renamed { .. } | FileStatus::Copied { .. } => (
            Some(last(|hunk| hunk.old_lines())),
            Some(last(|hunk| hunk.new_lines())),
        ),
    };
    Gutter { old, new }
}

/// How many digits `number` is written with.
fn digits(number: u32) -> u32 {
    number.checked_ilog10().unwrap_or(0) + 1
}

/// How many characters the longest line of `file` has.
fn widest_of(file: &FilePatch) -> usize {
    let lines = file.hunks().iter().flat_map(|hunk| hunk.lines());
    lines
        .map(|line| line.text.chars().count())
        .max()
        .unwrap_or(0)
}

fn file_view(file: &FilePatch, depth: usize, unseen: bool) -> FileView {
    let name = file.path().rsplit('/').next().unwrap_or(file.path());
    FileView {
        path: FilePath::new(file.path()),
        name: name.to_owned(),
        depth,
        status: file.status().clone(),
        added: file.added(),
        removed: file.removed(),
        unseen,
        generated: is_generated(file.path()),
    }
}
