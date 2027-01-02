//! The files of a change: what it does to each, as the state holds it.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use komrade_hq_shell::FilePath;
use komrade_review_api::ChangedFile;
use komrade_review_diff::{FilePatch, FileStatus, Layout, Patch};

use crate::generated::is_generated;
use crate::since::{FileStands, Known, Marks, NewLines, NthNew, Shows};
use crate::tabs::columns_of;
use crate::tree::{FolderPath, FolderView, Tree, TreeRow, TreeView};
use crate::view::{Extent, FileView, Fold, Gutter};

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
    Read(Box<Listings>),
    /// What was said is no patch.
    Unreadable,
}

impl Files {
    /// Reads the files of a change as review says them: the patches of its files, one after the other, are its
    /// diff. `marks` say how I stand with them.
    pub(crate) fn read(files: &[ChangedFile], marks: Marks) -> Self {
        let diff: String = files.iter().map(|file| file.patch.as_str()).collect();
        match diff.parse() {
            Ok(patch) => Self::Read(Box::new(Listings::of(Arc::new(patch), marks))),
            Err(_) => Self::Unreadable,
        }
    }
}

/// The files of a change at one head, listed as each of [`Shows`] has them. Each list is shared with the view that shows
/// every file, which lays them out as they come in sight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listings {
    patch: Arc<Patch>,
    /// What is counted of each file of the patch, in the order of that, so a mark counts nothing again.
    counted: Arc<[Listed]>,
    marks: Marks,
    /// The files of the patch that are not new, and have something of mine that was not sent.
    unsent: BTreeSet<usize>,
    all: Arc<ReadFiles>,
    /// The ones that are new, and those of `unsent`. The same as `all` while nothing is told apart.
    new: Arc<ReadFiles>,
}

impl Listings {
    fn of(patch: Arc<Patch>, marks: Marks) -> Self {
        let files = patch.files().iter().enumerate();
        let counted = files.map(|(at, file)| Listed::of(file, 0, at, 0)).collect();
        Self::listed(patch, counted, marks, BTreeSet::new())
    }

    fn listed(
        patch: Arc<Patch>,
        counted: Arc<[Listed]>,
        marks: Marks,
        unsent: BTreeSet<usize>,
    ) -> Self {
        let every = 0..counted.len();
        let all = Arc::new(ReadFiles::of(
            &patch,
            &counted,
            &marks,
            &BTreeSet::new(),
            every.clone().collect(),
        ));
        let is_told_apart = |file: &usize| marks.is_new(*file) || unsent.contains(file);
        let new: Vec<usize> = every.filter(is_told_apart).collect();
        let is_every_one = new.len() == counted.len() && unsent.is_empty();
        let new = match is_every_one {
            true => Arc::clone(&all),
            false => Arc::new(ReadFiles::of(&patch, &counted, &marks, &unsent, new)),
        };
        Self {
            patch,
            counted,
            marks,
            unsent,
            all,
            new,
        }
    }

    /// The same files, now that I stand with them as `marks` says. Which of them have something that was not sent is said
    /// [again](Self::with_unsent).
    pub(crate) fn marked(&self, marks: Marks) -> Self {
        Self::listed(
            Arc::clone(&self.patch),
            Arc::clone(&self.counted),
            marks,
            BTreeSet::new(),
        )
    }

    /// The same files, now that the ones at `paths` have something of mine that was not sent, so that they are listed among
    /// the new ones. None when they are listed already.
    pub(crate) fn with_unsent(&self, paths: &BTreeSet<FilePath>) -> Option<Self> {
        let files = self.patch.files().iter().enumerate();
        let has_some = |path: &str| paths.iter().any(|it| it.as_str() == path);
        let unsent = files.filter(|(at, file)| !self.marks.is_new(*at) && has_some(file.path()));
        let unsent: BTreeSet<usize> = unsent.map(|(at, _)| at).collect();
        (unsent != self.unsent).then(|| {
            Self::listed(
                Arc::clone(&self.patch),
                Arc::clone(&self.counted),
                self.marks.clone(),
                unsent,
            )
        })
    }

    /// Where the first new file is in the list of the new ones: one that is there for what was not sent may come before it.
    pub(crate) fn first_new(&self) -> Option<usize> {
        match self.marks.known() {
            Known::NotYet => None,
            Known::AllNew(_) => (self.new.count() > 0).then_some(0),
            Known::New(_) => self.new.news.keys().next().copied(),
        }
    }

    pub(crate) fn as_shown(&self, shows: Shows) -> &Arc<ReadFiles> {
        match shows {
            Shows::New => &self.new,
            Shows::All => &self.all,
        }
    }

    pub(crate) fn marks(&self) -> &Marks {
        &self.marks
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
    /// The lines that are new since my last look, of each file that is told apart as new, by where it is in `listed`.
    news: BTreeMap<usize, NewLines>,
    /// How many lines the change adds, over all its files.
    added: u32,
    /// How many lines the change removes, over all its files.
    removed: u32,
    viewed: usize,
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
    /// The `files` of `patch`, as `marks` say how I stand with them, of which the ones in `kept` are listed for what I did not
    /// send. `counted` is what is counted of each file of it.
    fn of(
        patch: &Arc<Patch>,
        counted: &[Listed],
        marks: &Marks,
        kept: &BTreeSet<usize>,
        files: Vec<usize>,
    ) -> Self {
        let paths = files.iter().map(|&file| patch.files()[file].path());
        let tree = Tree::grow(paths, |at, depth| {
            let file = files[at];
            let stands = FileStands {
                is_kept: kept.contains(&file),
                ..marks.of_file(file, patch.files()[file].path())
            };
            file_view(&patch.files()[file], depth, stands)
        });
        let mut listed = Vec::new();
        let mut news = BTreeMap::new();
        for &(row, at) in tree.files() {
            let file = files[at];
            if let Some(lines) = marks.news_of(file) {
                news.insert(listed.len(), lines.clone());
            }
            listed.push(Listed {
                row,
                ..counted[file]
            });
        }
        let whole = 0..listed.len();
        Self::with(
            vec![Arc::clone(patch)],
            vec![(None, whole)],
            news,
            tree,
            listed,
        )
    }

    /// The changes of a workspace that has a folder for each repository, one after the other: each with the name that its files are
    /// under, and what was read of it when something was.
    pub(crate) fn in_folders(changes: &[(String, Option<Arc<ReadFiles>>)]) -> Self {
        let mut patches = Vec::new();
        let mut of_changes = Vec::new();
        // Each file as its own change lists it, with the name of its repository and what is new in it.
        let mut files: Vec<(&str, &FileView, Listed, Option<&NewLines>)> = Vec::new();
        for (name, read) in changes {
            let first = files.len();
            if let Some(read) = read {
                let patch = patches.len();
                patches.extend(read.patches.iter().cloned());
                files.extend(read.listed.iter().enumerate().filter_map(|(at, listed)| {
                    let TreeRow::File(view) = &read.tree.rows()[listed.row] else {
                        return None;
                    };
                    let listed = Listed { patch, ..*listed };
                    Some((name.as_str(), view, listed, read.news.get(&at)))
                }));
            }
            of_changes.push((Some(name.clone()), first..files.len()));
        }
        let paths = files
            .iter()
            .map(|(name, view, ..)| (*name, view.path.as_str()));
        let names = changes.iter().map(|(name, _)| name.as_str());
        let tree = Tree::grow_in_repositories(names, paths, |at, depth| {
            let (name, view, ..) = files[at];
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
        let news = tree.files().iter().enumerate();
        let news = news.filter_map(|(position, &(_, at))| Some((position, files[at].3?.clone())));
        let news = news.collect();
        Self::with(patches, of_changes, news, tree, listed)
    }

    /// The files `listed` of `patches`, with what is worked out over all of them.
    fn with(
        patches: Vec<Arc<Patch>>,
        changes: Vec<(Option<String>, Range<usize>)>,
        news: BTreeMap<usize, NewLines>,
        tree: Tree,
        listed: Vec<Listed>,
    ) -> Self {
        let (names, of_changes) = changes.into_iter().unzip();
        let mut by_path = BTreeMap::new();
        let (mut added, mut removed, mut viewed) = (0, 0, 0);
        for (position, listed) in listed.iter().enumerate() {
            if let TreeRow::File(view) = &tree.rows()[listed.row] {
                added += view.added;
                removed += view.removed;
                viewed += usize::from(view.stands.is_viewed);
                by_path.entry(view.path.clone()).or_insert(position);
            }
        }
        Self {
            patches,
            of_changes,
            names,
            news,
            added,
            removed,
            viewed,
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

    /// Whether each change has a folder of its own at the root of the tree.
    pub(crate) fn is_in_folders(&self) -> bool {
        self.names.iter().any(Option::is_some)
    }

    /// How many of the files I viewed as they are now.
    pub(crate) fn viewed(&self) -> usize {
        self.viewed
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
            nth: self.nth_new(position),
        })
    }

    /// Where the file at `position` is among the new ones, when it is told apart as one.
    fn nth_new(&self, position: usize) -> Option<NthNew> {
        self.news.get(&position)?;
        Some(NthNew {
            nth: self.news.range(..=position).count(),
            of: self.news.len(),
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

    /// The lines of the file at `position` that are new since my last look, when it is told apart as new.
    pub(crate) fn news_of(&self, position: usize) -> Option<&NewLines> {
        self.news.get(&position)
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
    pub(crate) nth: Option<NthNew>,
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

/// How many letters wide the longest line of `file` is drawn.
fn widest_of(file: &FilePatch) -> usize {
    let lines = file.hunks().iter().flat_map(|hunk| hunk.lines());
    lines.map(|line| columns_of(&line.text)).max().unwrap_or(0)
}

/// The path of a file that is at `path` in the repository `name` of a workspace of several.
pub(crate) fn below(name: &str, path: &FilePath) -> FilePath {
    FilePath::new(format!("{name}/{path}"))
}

fn file_view(file: &FilePatch, depth: usize, stands: FileStands) -> FileView {
    let name = file.path().rsplit('/').next().unwrap_or(file.path());
    FileView {
        path: FilePath::new(file.path()),
        path_in_repository: FilePath::new(file.path()),
        name: name.to_owned(),
        depth,
        status: file.status().clone(),
        added: file.added(),
        removed: file.removed(),
        stands,
        generated: is_generated(file.path()),
    }
}
