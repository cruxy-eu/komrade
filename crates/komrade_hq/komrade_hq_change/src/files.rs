//! The files of a change: what it does to each, as the state holds it.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use komrade_hq_shell::FilePath;
use komrade_review_api::ChangedFile;
use komrade_review_diff::{FilePatch, FileStatus, Layout, Patch};

use crate::generated::is_generated;
use crate::tree::{FolderPath, FolderView, Tree, TreeRow, TreeView};
use crate::view::{Extent, FileView, Fold, Gutter};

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
            Ok(patch) => Self::Read(Arc::new(ReadFiles::of(Arc::new(patch), unseen))),
            Err(_) => Self::Unreadable,
        }
    }

    /// The same files, with other lines that are new since my last look.
    pub(crate) fn with_unseen(self, unseen: Vec<UnseenLines>) -> Self {
        match self {
            Self::Read(read) => {
                let patch = read.patches.first().cloned().unwrap_or_default();
                Self::Read(Arc::new(ReadFiles::of(patch, unseen)))
            }
            Self::Unreadable => Self::Unreadable,
        }
    }
}

/// A change that was read, or the changes of a workspace that has a folder for each repository, one after the other, with everything
/// about their files that stays the same until one is said again: it is worked out once, when the files arrive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReadFiles {
    /// The patch of each change.
    patches: Vec<Arc<Patch>>,
    /// Which of the listed files are of each change. The ones of one change are together.
    of_changes: Vec<Range<usize>>,
    /// The name that the files of each change are under in the tree. The change of a workspace that is its worktree has
    /// none.
    names: Vec<Option<String>>,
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
    /// The files that show every line they have, by where each is in `listed`.
    whole: BTreeMap<usize, Arc<FilePatch>>,
}

/// One file as it is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Listed {
    /// Which patch it is in.
    patch: usize,
    /// Where it is among the files of that patch.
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

impl Listed {
    /// The file `file` of the patch `patch`, whose row in the tree is `row`, as `shown` has its lines.
    fn of(shown: &FilePatch, patch: usize, file: usize, row: usize) -> Self {
        let rows = |layout| -> usize {
            let hunks = shown.hunks().iter();
            hunks.map(|hunk| 1 + hunk.row_count(layout)).sum()
        };
        Self {
            patch,
            file,
            row,
            lines: shown.hunks().iter().map(|hunk| hunk.lines().len()).sum(),
            unified: rows(Layout::Unified),
            split: rows(Layout::Split),
            gutter: gutter_of(shown),
            widest: widest_of(shown),
        }
    }
}

impl ReadFiles {
    fn of(patch: Arc<Patch>, unseen: Vec<UnseenLines>) -> Self {
        let with_unseen: BTreeSet<&str> = unseen.iter().map(|lines| lines.path.as_str()).collect();
        let tree = Tree::grow(patch.files().iter().map(FilePatch::path), |at, depth| {
            let file = &patch.files()[at];
            file_view(file, depth, with_unseen.contains(file.path()))
        });
        let mut listed = Vec::new();
        for &(row, at) in tree.files() {
            listed.push(Listed::of(&patch.files()[at], 0, at, row));
        }
        let whole = 0..listed.len();
        Self::with(vec![patch], vec![(None, whole)], unseen, tree, listed)
    }

    /// The changes of a workspace that has a folder for each repository, one after the other: each with the name that its files are
    /// under, and what was read of it when something was.
    pub(crate) fn in_folders(changes: &[(String, Option<Arc<ReadFiles>>)]) -> Self {
        let mut patches = Vec::new();
        let mut of_changes = Vec::new();
        let mut unseen = Vec::new();
        // Each file as its own change lists it, with the name of its repository.
        let mut files: Vec<(&str, &FileView, Listed)> = Vec::new();
        for (name, read) in changes {
            let first = files.len();
            if let Some(read) = read {
                let patch = patches.len();
                patches.extend(read.patches.iter().cloned());
                unseen.extend(read.unseen.iter().map(|lines| UnseenLines {
                    path: below(name, &lines.path),
                    ..lines.clone()
                }));
                files.extend(read.listed.iter().filter_map(|listed| {
                    let TreeRow::File(view) = &read.tree.rows()[listed.row] else {
                        return None;
                    };
                    Some((name.as_str(), view, Listed { patch, ..*listed }))
                }));
            }
            of_changes.push((Some(name.clone()), first..files.len()));
        }
        let paths = files
            .iter()
            .map(|(name, view, _)| (*name, view.path.as_str()));
        let names = changes.iter().map(|(name, _)| name.as_str());
        let tree = Tree::grow_in_repositories(names, paths, |at, depth| {
            let (name, view, _) = files[at];
            FileView {
                path: below(name, &view.path),
                depth,
                ..view.clone()
            }
        });
        let listed = tree
            .files()
            .iter()
            .map(|&(row, at)| Listed { row, ..files[at].2 })
            .collect();
        Self::with(patches, of_changes, unseen, tree, listed)
    }

    /// The files `listed` of `patches`, with what is worked out over all of them.
    fn with(
        patches: Vec<Arc<Patch>>,
        changes: Vec<(Option<String>, Range<usize>)>,
        unseen: Vec<UnseenLines>,
        tree: Tree,
        listed: Vec<Listed>,
    ) -> Self {
        let (names, of_changes) = changes.into_iter().unzip();
        let mut by_path = BTreeMap::new();
        let (mut added, mut removed) = (0, 0);
        for (position, listed) in listed.iter().enumerate() {
            if let TreeRow::File(view) = &tree.rows()[listed.row] {
                added += view.added;
                removed += view.removed;
                by_path.entry(view.path.clone()).or_insert(position);
            }
        }
        Self {
            patches,
            of_changes,
            names,
            unseen,
            added,
            removed,
            tree,
            widest: widest_line(&listed),
            widest_gutter: widest_gutter(&listed),
            listed,
            by_path,
            whole: BTreeMap::new(),
        }
    }

    /// The same files, of which each of `whole` shows every line it has, by where it is among the listed files.
    pub(crate) fn with_whole(&self, whole: BTreeMap<usize, Arc<FilePatch>>) -> Self {
        let mut listed = self.listed.clone();
        for (position, patch) in &whole {
            if let Some(it) = listed.get_mut(*position) {
                *it = Listed::of(patch, it.patch, it.file, it.row);
            }
        }
        Self {
            widest: widest_line(&listed),
            widest_gutter: widest_gutter(&listed),
            listed,
            whole,
            ..self.clone()
        }
    }

    /// Which of the listed files are of the change `change`, by where it is among the changes.
    pub(crate) fn of_change(&self, change: usize) -> Range<usize> {
        self.of_changes.get(change).cloned().unwrap_or(0..0)
    }

    /// The change that the file at `position` among the listed files is of.
    pub(crate) fn change_of(&self, position: usize) -> usize {
        let mut changes = self.of_changes.iter();
        changes
            .position(|files| files.contains(&position))
            .unwrap_or_default()
    }

    /// How many changes these are the files of.
    pub(crate) fn changes(&self) -> usize {
        self.of_changes.len()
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

    /// The tree with each folder as `fold` says.
    pub(crate) fn tree(&self, fold: impl Fn(&FolderView) -> Fold) -> TreeView {
        self.tree.view(fold)
    }

    /// Where the file at `path` is among the listed files.
    pub(crate) fn position_of(&self, path: &FilePath) -> Option<usize> {
        self.by_path.get(path).copied()
    }

    /// Where the file at `path` in the repository of the change `change` is among the listed files.
    pub(crate) fn position_in(&self, change: usize, path: &FilePath) -> Option<usize> {
        match self.names.get(change)? {
            Some(name) => self.position_of(&below(name, path)),
            None => self.position_of(path),
        }
    }

    /// Where the file at `file` of `before` is among the files of the change `change`, or the nearest one that is still
    /// there: of the files that its change had then, the next one, or else the one before it.
    pub(crate) fn nearest_in(&self, change: usize, before: &Self, file: usize) -> Option<usize> {
        let files = before.of_change(before.change_of(file));
        let next = file..files.end;
        let previous = (files.start..file).rev();
        next.chain(previous)
            .filter_map(|file| before.file(file))
            .find_map(|listed| self.position_in(change, &listed.view.path_in_repository))
    }

    /// The change that the folder at `path` of the tree is of, and its path in the repository of that one: empty for the
    /// folder that is the repository.
    pub(crate) fn folder_in_repository(&self, path: &FolderPath) -> Option<(usize, FolderPath)> {
        let holders = self.names.iter().enumerate();
        let inside = |(change, name): (usize, &Option<String>)| {
            Some((change, path.in_repository(name.as_deref())?))
        };
        holders.filter_map(inside).next()
    }

    /// The file at `position` among the listed files.
    pub(crate) fn file(&self, position: usize) -> Option<ListedFile<'_>> {
        let listed = self.listed.get(position)?;
        let TreeRow::File(view) = &self.tree.rows()[listed.row] else {
            return None;
        };
        let whole = self.whole.get(&position);
        Some(ListedFile {
            patch: whole.map_or(&self.patches[listed.patch].files()[listed.file], |it| it),
            extent: match whole {
                Some(_) => Extent::Whole,
                None => Extent::Changes,
            },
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
    pub(crate) extent: Extent,
    pub(crate) view: &'a FileView,
    pub(crate) row: usize,
    /// How many lines its hunks have.
    pub(crate) lines: usize,
    pub(crate) gutter: Gutter,
}

/// How many characters the longest line of `listed` has.
fn widest_line(listed: &[Listed]) -> usize {
    listed.iter().map(|it| it.widest).max().unwrap_or(0)
}

/// The widest gutter of any of `listed`.
fn widest_gutter(listed: &[Listed]) -> Gutter {
    let widest = |side: fn(&Gutter) -> Option<u32>| {
        let sides = listed.iter().filter_map(|it| side(&it.gutter));
        sides.max()
    };
    Gutter {
        old: widest(|gutter| gutter.old),
        new: widest(|gutter| gutter.new),
    }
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

/// The path of a file that is at `path` in the repository `name` of a workspace of several.
pub(crate) fn below(name: &str, path: &FilePath) -> FilePath {
    FilePath::new(format!("{name}/{path}"))
}

fn file_view(file: &FilePatch, depth: usize, unseen: bool) -> FileView {
    let name = file.path().rsplit('/').next().unwrap_or(file.path());
    FileView {
        path: FilePath::new(file.path()),
        path_in_repository: FilePath::new(file.path()),
        name: name.to_owned(),
        depth,
        status: file.status().clone(),
        added: file.added(),
        removed: file.removed(),
        unseen,
        generated: is_generated(file.path()),
    }
}
